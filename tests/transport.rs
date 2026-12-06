use std::io::Write;

use flate2::{
    Compression,
    write::{DeflateEncoder, GzEncoder},
};
use pascaloxide::lsp::transport::Transport;

const MSG: &str = r#"{"jsonrpc":"2.0","id":1,"method":"shutdown"}"#;

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn framed(body: &[u8], encoding: Option<&str>) -> Vec<u8> {
    let mut input = format!("Content-Length: {}\r\n", body.len()).into_bytes();
    if let Some(enc) = encoding {
        input.extend(format!("Content-Encoding: {enc}\r\n").into_bytes());
    }
    input.extend(b"\r\n");
    input.extend_from_slice(body);
    input
}

#[test]
fn write_message_emits_content_type_header() {
    let mut out = Vec::new();
    let mut t = Transport::new(&b""[..], &mut out);
    t.write_message("{}").unwrap();
    assert_eq!(
        out,
        b"Content-Length: 2\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}"
    );
}

#[test]
fn read_message_roundtrips_gzip_body() {
    // Content-Length applies to the compressed body; the value of
    // Content-Encoding is matched case-insensitively.
    let compressed = gzip(MSG.as_bytes());
    let input = framed(&compressed, Some("GZip"));
    let mut t = Transport::new(&input[..], Vec::new());
    assert_eq!(t.read_message().unwrap().as_deref(), Some(MSG));
}

#[test]
fn read_message_roundtrips_deflate_body() {
    let compressed = deflate(MSG.as_bytes());
    let input = framed(&compressed, Some("deflate"));
    let mut t = Transport::new(&input[..], Vec::new());
    assert_eq!(t.read_message().unwrap().as_deref(), Some(MSG));
}

#[test]
fn read_message_passes_through_raw_and_identity_bodies() {
    for input in [
        framed(MSG.as_bytes(), None),
        framed(MSG.as_bytes(), Some("identity")),
    ] {
        let mut t = Transport::new(&input[..], Vec::new());
        assert_eq!(t.read_message().unwrap().as_deref(), Some(MSG));
    }
}

#[test]
fn read_message_reads_multiple_messages_in_sequence() {
    let mut input = framed(MSG.as_bytes(), None);
    let second = r#"{"jsonrpc":"2.0","method":"exit"}"#;
    input.extend(framed(second.as_bytes(), Some("identity")));
    let mut t = Transport::new(&input[..], Vec::new());
    assert_eq!(t.read_message().unwrap().as_deref(), Some(MSG));
    assert_eq!(t.read_message().unwrap().as_deref(), Some(second));
    assert_eq!(t.read_message().unwrap(), None);
}

#[test]
fn read_message_rejects_unknown_content_encoding() {
    let input = framed(b"{}", Some("br"));
    let mut t = Transport::new(&input[..], Vec::new());
    let err = t.read_message().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("br"), "{err}");
}

#[test]
fn read_message_rejects_truncated_gzip_body() {
    let compressed = gzip(MSG.as_bytes());
    let input = framed(&compressed[..compressed.len() - 4], Some("gzip"));
    let mut t = Transport::new(&input[..], Vec::new());
    let err = t.read_message().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{err}");
}
