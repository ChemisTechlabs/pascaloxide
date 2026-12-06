use std::io::Write;

use lsp_types::{
    ApplyWorkspaceEditParams, OptionalVersionedTextDocumentIdentifier, TextDocumentEdit, Uri,
    WorkspaceEdit,
};
use serde_json::Value;

use crate::lsp::transport::Transport;
use crate::server::context::ServerContext;

pub fn send_apply_edit<R: std::io::Read, W: Write>(
    ctx: &ServerContext,
    transport: &mut Transport<R, W>,
    label: &str,
    edit: WorkspaceEdit,
) {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let id = format!("_{n}");
    let version: Option<i32> = if ctx.client_name == "Sublime Text LSP" {
        None
    } else {
        Some(0)
    };
    let edit = match edit.changes {
        Some(changes) => WorkspaceEdit {
            document_changes: Some(lsp_types::DocumentChanges::Edits(
                changes
                    .into_iter()
                    .map(|(uri, edits)| TextDocumentEdit {
                        text_document: OptionalVersionedTextDocumentIdentifier { uri, version },
                        edits: edits.into_iter().map(lsp_types::OneOf::Left).collect(),
                    })
                    .collect(),
            )),
            ..Default::default()
        },
        None => edit,
    };
    let params = ApplyWorkspaceEditParams {
        label: Some(label.to_string()),
        edit,
    };
    let msg = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "workspace/applyEdit",
        "params": serde_json::to_value(params).unwrap_or(Value::Null),
    });
    if let Ok(text) = serde_json::to_string(&msg) {
        let _ = transport.write_message(&text);
    }
}

pub fn whole_file_edit(uri: &Uri, text: &str) -> WorkspaceEdit {
    #[allow(clippy::mutable_key_type)]
    let mut changes = std::collections::HashMap::new();
    changes.insert(
        uri.clone(),
        vec![lsp_types::TextEdit {
            range: lsp_types::Range {
                start: lsp_types::Position {
                    line: 0,
                    character: 0,
                },
                end: lsp_types::Position {
                    line: u32::MAX,
                    character: u32::MAX,
                },
            },
            new_text: text.to_string(),
        }],
    );
    WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    }
}
