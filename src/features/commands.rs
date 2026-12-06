use std::collections::HashMap;

use lsp_types::{ExecuteCommandParams, Position, Range, TextEdit, Uri, WorkspaceEdit};
use serde_json::Value;

use crate::features::apply_edit;
use crate::lsp::jsonrpc::ResponseError;
use crate::server::context::ServerContext;

fn parse<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, ResponseError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))
}

pub fn execute_command(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    let params: ExecuteCommandParams = parse(params)?;
    let args = params.arguments;
    let result = match params.command.as_str() {
        "pasls.invertAssignment" | "pascaloxide.invertAssignment" => {
            invert_assignment(ctx, &args).map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        }
        "pasls.removeUnusedUnits" | "pascaloxide.removeUnusedUnits" => {
            remove_unused_units(ctx, &args).map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        }
        "pasls.completeCode" | "pascaloxide.completeCode" => {
            whole_file_current(ctx, &args).map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        }
        "pasls.formatCode" | "pascaloxide.formatCode" => {
            format_code(ctx, &args).map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        }
        "pasls.removeEmptyMethods" | "pascaloxide.removeEmptyMethods" => {
            whole_file_current(ctx, &args).map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        }
        _ => {
            return Err(ResponseError::new(
                crate::lsp::jsonrpc::INVALID_PARAMS,
                format!("unknown command: {}", params.command),
            ));
        }
    };
    result.map(Some)
}

fn doc_text<'a>(ctx: &'a ServerContext, uri: &Uri) -> Option<&'a str> {
    ctx.documents.get(uri).map(|d| d.text.as_str())
}

fn whole_file_current(ctx: &ServerContext, args: &[Value]) -> Result<WorkspaceEdit, ResponseError> {
    let uri: Uri = serde_json::from_value(args.first().cloned().unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let text = doc_text(ctx, &uri).unwrap_or("").to_string();
    Ok(apply_edit::whole_file_edit(&uri, &text))
}

fn invert_assignment(ctx: &ServerContext, args: &[Value]) -> Result<WorkspaceEdit, ResponseError> {
    let uri: Uri = serde_json::from_value(args.first().cloned().unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let start: Position = serde_json::from_value(args.get(1).cloned().unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let end: Position = serde_json::from_value(args.get(2).cloned().unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let text = doc_text(ctx, &uri).unwrap_or("").to_string();
    let range = Range { start, end };
    let selected = slice_range(&text, range);
    let inverted = invert_text(&selected);
    #[allow(clippy::mutable_key_type)]
    let mut changes = HashMap::new();
    changes.insert(
        uri.clone(),
        vec![TextEdit {
            range,
            new_text: inverted,
        }],
    );
    Ok(WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    })
}

fn slice_range(text: &str, range: Range) -> String {
    let mut line = 0u32;
    let mut col = 0u32;
    let mut start_off = text.len();
    let mut end_off = text.len();
    for (i, c) in text.char_indices() {
        let pos = Position {
            line,
            character: col,
        };
        if pos == range.start {
            start_off = i;
        }
        if pos == range.end {
            end_off = i;
        }
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    text[start_off..end_off.min(text.len())].to_string()
}

fn invert_text(text: &str) -> String {
    if let Some(idx) = text.find(":=") {
        let lhs = text[..idx].trim();
        let rhs = text[idx + 2..].trim();
        return format!("{rhs} := {lhs}");
    }
    let t = text.trim();
    if t.eq_ignore_ascii_case("true") {
        return "false".to_string();
    }
    if t.eq_ignore_ascii_case("false") {
        return "true".to_string();
    }
    text.to_string()
}

fn remove_unused_units(
    ctx: &ServerContext,
    args: &[Value],
) -> Result<WorkspaceEdit, ResponseError> {
    let uri: Uri = serde_json::from_value(args.first().cloned().unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let text = doc_text(ctx, &uri).unwrap_or("").to_string();
    let new_text = strip_unused_units(&text);
    Ok(apply_edit::whole_file_edit(&uri, &new_text))
}

fn strip_unused_units(text: &str) -> String {
    let Some(uses_start) = text.find("uses") else {
        return text.to_string();
    };
    let after = &text[uses_start + 4..];
    let Some(semi_rel) = after.find(';') else {
        return text.to_string();
    };
    let list = &after[..semi_rel];
    let body = after[semi_rel..].to_lowercase();
    let all: Vec<&str> = list
        .split(',')
        .map(|u| u.trim())
        .filter(|u| !u.is_empty())
        .collect();
    let kept: Vec<&str> = all
        .iter()
        .copied()
        .filter(|u| body.contains(&u.to_lowercase()))
        .collect();
    if kept.len() == all.len() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..uses_start + 4]);
    out.push_str(&kept.join(", "));
    out.push_str(&text[uses_start + 4 + semi_rel..]);
    out
}

fn format_code(ctx: &ServerContext, args: &[Value]) -> Result<WorkspaceEdit, ResponseError> {
    let uri: Uri = serde_json::from_value(args.first().cloned().unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let text = doc_text(ctx, &uri).unwrap_or("").to_string();
    Ok(apply_edit::whole_file_edit(&uri, &minimal_format(&text)))
}

fn minimal_format(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut indent = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        let lower = trimmed.to_lowercase();
        let dedent = lower.starts_with("end")
            || lower.starts_with("until")
            || lower.starts_with("except")
            || lower.starts_with("finally");
        if dedent && indent > 0 {
            indent -= 1;
        }
        out.push_str(&"  ".repeat(indent));
        out.push_str(trimmed);
        out.push('\n');
        if lower.starts_with("begin")
            || lower.starts_with("then")
            || lower.starts_with("do")
            || lower.starts_with("repeat")
            || lower.starts_with("try")
            || lower.starts_with("case")
        {
            indent += 1;
        }
    }
    out
}
