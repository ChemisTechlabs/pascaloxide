use std::io::Write;

use lsp_types::{
    Diagnostic, DiagnosticSeverity, MessageType, NumberOrString, Position,
    PublishDiagnosticsParams, Range, Uri,
};
use serde_json::Value;

use crate::lsp::transport::Transport;
use crate::pascal::parse;
use crate::server::context::ServerContext;

pub fn check_and_publish<R: std::io::Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    uri: &Uri,
) {
    if !ctx.settings.check_syntax {
        return;
    }
    let Some(doc) = ctx.documents.get_mut(uri) else {
        return;
    };
    doc.reparse();
    let file = uri.path().to_string();
    let (_, errors) = parse::parse(&doc.text);
    let diagnostics: Vec<Diagnostic> = errors
        .iter()
        .map(|e| Diagnostic {
            range: Range {
                start: Position {
                    line: e.line as u32,
                    character: e.col as u32,
                },
                end: Position {
                    line: e.line as u32,
                    character: e.col as u32 + 1,
                },
            },
            severity: Some(DiagnosticSeverity::ERROR),
            code: Some(NumberOrString::Number(1)),
            source: Some("pascaloxide".to_string()),
            message: format!("{}({},{}) : {}", file, e.line, e.col, e.message),
            ..Default::default()
        })
        .collect();
    for e in &errors {
        eprintln!(
            "Syntax Error -> {}({},{}) : {}",
            file, e.line, e.col, e.message
        );
    }
    if ctx.settings.show_syntax_errors && !diagnostics.is_empty() {
        let params = serde_json::json!({
            "type": MessageType::ERROR,
            "message": format!("\u{26a0}\u{fe0f} {}", diagnostics[0].message),
        });
        let _ = transport.notify("window/showMessage", params);
    }
    if ctx.settings.publish_diagnostics {
        let version = ctx.documents.get(uri).map(|d| d.version);
        let params = PublishDiagnosticsParams {
            uri: uri.clone(),
            diagnostics,
            version,
        };
        let _ = transport.notify(
            "textDocument/publishDiagnostics",
            serde_json::to_value(params).unwrap_or(Value::Null),
        );
    }
}

pub fn clear_diagnostics<R: std::io::Read, W: Write>(
    ctx: &ServerContext,
    transport: &mut Transport<R, W>,
    uri: &Uri,
) {
    if !ctx.settings.publish_diagnostics {
        return;
    }
    let params = PublishDiagnosticsParams {
        uri: uri.clone(),
        diagnostics: Vec::new(),
        version: ctx.documents.get(uri).map(|d| d.version),
    };
    let _ = transport.notify(
        "textDocument/publishDiagnostics",
        serde_json::to_value(params).unwrap_or(Value::Null),
    );
}
