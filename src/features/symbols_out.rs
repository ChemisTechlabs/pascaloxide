use lsp_types::{DocumentSymbolParams, DocumentSymbolResponse, WorkspaceSymbolParams};
use serde_json::Value;

use crate::lsp::jsonrpc::ResponseError;
use crate::semantic::symbols::{self, SymbolOptions};
use crate::server::context::ServerContext;

pub fn document_symbol(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    if !ctx.settings.document_symbols {
        return Ok(None);
    }
    let params: DocumentSymbolParams = serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let uri = params.text_document.uri;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
    let opts = SymbolOptions::from_settings(&ctx.settings);
    let response = if ctx.hierarchical_symbols && !ctx.settings.flat_symbol_mode {
        DocumentSymbolResponse::Nested(symbols::document_symbols(&doc.text, tree, &opts))
    } else {
        DocumentSymbolResponse::Flat(symbols::flat_symbols(&uri, &doc.text, tree, &opts))
    };
    serde_json::to_value(response)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

pub fn workspace_symbol(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    if !ctx.settings.workspace_symbols {
        return Ok(None);
    }
    let params: WorkspaceSymbolParams = serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?;
    let query = params.query.to_lowercase();
    let opts = SymbolOptions::from_settings(&ctx.settings);
    let mut out = Vec::new();
    // Non-recursive scan of the effective workspace folders with
    // scanFilePatterns (PLAN.md §3/§5).
    for folder in ctx.effective_workspace_folders() {
        let path = std::path::PathBuf::from(folder.path().as_str());
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if !entry_path.is_file() {
                continue;
            }
            let Some(name) = entry_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let matches = ctx
                .settings
                .scan_file_patterns
                .iter()
                .any(|pat| glob_match(pat, name));
            if !matches {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&entry_path) else {
                continue;
            };
            let (tree, _) = crate::pascal::parse::parse(&text);
            let uri = crate::semantic::resolver::uri_for_path(&entry_path)
                .unwrap_or_else(|| folder.clone());
            for sym in symbols::flat_symbols(&uri, &text, &tree, &opts) {
                if query.is_empty() || sym.name.to_lowercase().contains(&query) {
                    out.push(sym);
                }
            }
        }
    }
    serde_json::to_value(out)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

fn glob_match(pattern: &str, name: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix('*') {
        name.ends_with(suffix)
    } else {
        pattern == name
    }
}
