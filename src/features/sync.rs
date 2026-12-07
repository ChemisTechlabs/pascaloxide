use std::io::Write;

use lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    DidSaveTextDocumentParams,
};
use serde_json::Value;

use crate::features::{diagnostics, inactive};
use crate::lsp::jsonrpc::ResponseError;
use crate::lsp::transport::Transport;
use crate::server::context::{Document, ServerContext};

pub fn did_open<R: std::io::Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    params: Option<Value>,
) -> Result<(), ResponseError> {
    let params: DidOpenTextDocumentParams =
        serde_json::from_value(params.unwrap_or(Value::Null))
            .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let item = params.text_document;
    let mut doc = Document {
        uri: item.uri.clone(),
        language_id: item.language_id,
        version: item.version,
        text: item.text,
        tree: None,
    };
    doc.reparse();
    ctx.documents.insert(item.uri.clone(), doc);
    diagnostics::check_and_publish(ctx, transport, &item.uri);
    inactive::publish_inactive_regions(ctx, transport, &item.uri);
    Ok(())
}

pub fn did_change<R: std::io::Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    params: Option<Value>,
) -> Result<(), ResponseError> {
    let params: DidChangeTextDocumentParams = serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let uri = params.text_document.uri;
    let Some(doc) = ctx.documents.get_mut(&uri) else {
        return Ok(());
    };
    doc.version = params.text_document.version;
    for change in params.content_changes {
        doc.text = change.text;
    }
    doc.reparse();
    // Phase B (deliberate deviation from the pasls quirk where the didChange
    // check is commented out): republish diagnostics + inactive regions on
    // every change so Zed sees errors/warnings live.
    diagnostics::check_and_publish(ctx, transport, &uri);
    inactive::publish_inactive_regions(ctx, transport, &uri);
    Ok(())
}

pub fn did_save<R: std::io::Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    params: Option<Value>,
) -> Result<(), ResponseError> {
    let params: DidSaveTextDocumentParams =
        serde_json::from_value(params.unwrap_or(Value::Null))
            .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let uri = params.text_document.uri;
    if let (Some(text), Some(doc)) = (params.text, ctx.documents.get_mut(&uri)) {
        doc.text = text;
        doc.reparse();
    }
    if ctx.documents.contains_key(&uri) {
        diagnostics::check_and_publish(ctx, transport, &uri);
        inactive::publish_inactive_regions(ctx, transport, &uri);
    }
    Ok(())
}

pub fn did_close<R: std::io::Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    params: Option<Value>,
) -> Result<(), ResponseError> {
    let params: DidCloseTextDocumentParams = serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let uri = params.text_document.uri;
    ctx.documents.remove(&uri);
    diagnostics::clear_diagnostics(ctx, transport, &uri);
    Ok(())
}
