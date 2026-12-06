use std::io::{Read, Write};

use serde_json::Value;

use crate::features::{general, sync};
use crate::lsp::jsonrpc::{self, Message, ResponseError};
use crate::lsp::transport::Transport;
use crate::server::context::ServerContext;

pub fn run<R: Read, W: Write>(
    reader: R,
    writer: W,
    initial: &[(String, Value)],
) -> std::io::Result<()> {
    let mut transport = Transport::new(reader, writer);
    let mut ctx = ServerContext::default();
    for (n, (method, params)) in initial.iter().enumerate() {
        let id = jsonrpc::Id::String(format!("_{n}"));
        let result = handle_request(&mut ctx, &mut transport, method, Some(params.clone()));
        let resp = jsonrpc::response(&id, result);
        if let Ok(text) = serde_json::to_string(&resp) {
            let _ = transport.write_message(&text);
        }
    }
    while let Some(raw) = transport.read_message()? {
        match jsonrpc::parse_message(&raw) {
            Ok(Message::Request { id, method, params }) => {
                let result = handle_request(&mut ctx, &mut transport, &method, params);
                let resp = jsonrpc::response(&id, result);
                if let Ok(text) = serde_json::to_string(&resp) {
                    let _ = transport.write_message(&text);
                }
            }
            Ok(Message::Notification { method, params }) => {
                let _ = handle_notification(&mut ctx, &mut transport, &method, params);
            }
            Ok(Message::Response { .. }) => {}
            Err(e) => eprintln!("pascaloxide: dropping invalid message: {}", e.message),
        }
        if ctx.should_exit {
            break;
        }
    }
    Ok(())
}

fn handle_request<R: Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    method: &str,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    if method == "initialize" {
        return general::initialize(ctx, params);
    }
    if !ctx.initialized {
        return Err(ResponseError::new(
            jsonrpc::SERVER_NOT_INITIALIZED,
            "server not initialized",
        ));
    }
    match method {
        "shutdown" => general::shutdown(ctx),
        "$/cancelRequest" => Ok(None),
        "textDocument/documentSymbol" => crate::features::symbols_out::document_symbol(ctx, params),
        "workspace/symbol" => crate::features::symbols_out::workspace_symbol(ctx, params),
        "textDocument/definition" => crate::features::navigation::definition(ctx, params),
        "textDocument/declaration" => crate::features::navigation::declaration(ctx, params),
        "textDocument/implementation" => crate::features::navigation::implementation(ctx, params),
        "textDocument/hover" => crate::features::navigation::hover(ctx, params),
        "textDocument/documentHighlight" => {
            crate::features::navigation::document_highlight(ctx, params)
        }
        "textDocument/completion" => crate::features::navigation::completion(ctx, params),
        "textDocument/signatureHelp" => crate::features::signature::signature_help(ctx, params),
        // Stub: nil result, capability stays off (PLAN.md §2).
        "textDocument/codeAction" => Ok(None),
        // Stub: empty list, capability stays off (PLAN.md §2).
        "textDocument/inlayHint" => Ok(Some(serde_json::json!([]))),
        "textDocument/references" => crate::features::references::references(ctx, params),
        "textDocument/prepareRename" => crate::features::references::prepare_rename(ctx, params),
        "textDocument/rename" => crate::features::references::rename(ctx, params),
        "workspace/executeCommand" => {
            crate::features::commands::execute_command(ctx, transport, params)
        }
        _ => Err(ResponseError::new(
            jsonrpc::METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}

fn handle_notification<R: Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    method: &str,
    params: Option<Value>,
) -> Result<(), ResponseError> {
    match method {
        "initialized" => {
            ctx.initialized = true;
            Ok(())
        }
        "exit" => {
            ctx.should_exit = true;
            Ok(())
        }
        "textDocument/didOpen" => sync::did_open(ctx, transport, params),
        "textDocument/didChange" => sync::did_change(ctx, transport, params),
        "textDocument/didSave" => sync::did_save(ctx, transport, params),
        "textDocument/didClose" => sync::did_close(ctx, transport, params),
        "$/cancelRequest"
        | "workspace/didChangeConfiguration"
        | "workspace/didChangeWorkspaceFolders" => Ok(()),
        _ => Ok(()),
    }
}
