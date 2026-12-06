use std::io::{BufRead, BufReader, Read, Write};

pub struct Transport<R: Read, W: Write> {
    reader: BufReader<R>,
    writer: W,
}

impl<R: Read, W: Write> Transport<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer,
        }
    }

    pub fn read_message(&mut self) -> std::io::Result<Option<String>> {
        let mut content_length: Option<usize> = None;
        let mut content_encoding: Option<String> = None;
        loop {
            let mut line = String::new();
            let n = self.reader.read_line(&mut line)?;
            if n == 0 {
                return if content_length.is_some() {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "eof in message headers",
                    ))
                } else {
                    Ok(None)
                };
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if content_length.is_some() {
                    break;
                }
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if let Some(value) = lower.strip_prefix("content-length:") {
                content_length = Some(
                    value
                        .trim()
                        .parse::<usize>()
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?,
                );
            } else if let Some(value) = lower.strip_prefix("content-encoding:") {
                content_encoding = Some(value.trim().to_ascii_lowercase());
            }
        }
        // Content-Length applies to the received (possibly compressed) body.
        let mut buf = vec![0u8; content_length.unwrap()];
        self.reader.read_exact(&mut buf)?;
        let body = decode_body(&buf, content_encoding.as_deref())?;
        Ok(Some(String::from_utf8_lossy(&body).into_owned()))
    }

    pub fn write_message(&mut self, message: &str) -> std::io::Result<()> {
        write!(
            self.writer,
            "Content-Length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}",
            message.len(),
            message
        )?;
        self.writer.flush()
    }

    pub fn notify(&mut self, method: &str, params: serde_json::Value) -> std::io::Result<()> {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let text = serde_json::to_string(&msg).unwrap_or_else(|_| "{}".to_string());
        self.write_message(&text)
    }
}

/// Decompress a received body per its `Content-Encoding` header
/// (PLAN.md §6.4: compressed JSON is accepted). `gzip` and `deflate`
/// are decoded; absent/`identity` passes through raw; anything else is
/// an `InvalidData` error.
fn decode_body(buf: &[u8], content_encoding: Option<&str>) -> std::io::Result<Vec<u8>> {
    match content_encoding {
        None | Some("identity") => Ok(buf.to_vec()),
        Some("gzip") => {
            let mut out = Vec::new();
            std::io::copy(&mut flate2::read::GzDecoder::new(buf), &mut out)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            Ok(out)
        }
        Some("deflate") => {
            let mut out = Vec::new();
            std::io::copy(&mut flate2::read::DeflateDecoder::new(buf), &mut out)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            Ok(out)
        }
        Some(other) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unsupported content-encoding: {other}"),
        )),
    }
}
