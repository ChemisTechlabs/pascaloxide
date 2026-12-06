use std::collections::HashMap;

use lsp_types::{
    Location, Position, PrepareRenameResponse, ReferenceParams, RenameParams, TextEdit, Uri,
    WorkspaceEdit,
};
use serde_json::Value;

use crate::lsp::jsonrpc::ResponseError;
use crate::semantic::resolver;
use crate::server::context::ServerContext;

fn parse<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, ResponseError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))
}

fn project_files(root: &Uri) -> Vec<(Uri, String)> {
    let mut out = Vec::new();
    let root_path = std::path::PathBuf::from(root.path().as_str());
    collect_files(&root_path, &mut out);
    out
}

fn collect_files(dir: &std::path::Path, out: &mut Vec<(Uri, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && ["pas", "pp", "p"]
                .iter()
                .any(|ext| name.ends_with(&format!(".{ext}")))
            && let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(uri) = format!("file://{}", path.display()).parse::<Uri>()
        {
            out.push((uri, text));
        }
    }
}

fn identifier_from_params(
    ctx: &ServerContext,
    params: &lsp_types::TextDocumentPositionParams,
) -> Option<String> {
    let doc = ctx.documents.get(&params.text_document.uri)?;
    let tree = doc.tree.as_ref()?;
    resolver::identifier_at(
        &doc.text,
        tree,
        params.position.line,
        params.position.character,
    )
    .map(|(name, _)| name)
}

pub fn references(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    let params: ReferenceParams = parse(params)?;
    let Some(name) = identifier_from_params(ctx, &params.text_document_position) else {
        return Ok(None);
    };
    let root = ctx
        .root_uri
        .clone()
        .or_else(|| ctx.workspace_folders.first().cloned())
        .unwrap_or_else(|| params.text_document_position.text_document.uri.clone());
    let mut locations = Vec::new();
    if let Some(doc) = ctx
        .documents
        .get(&params.text_document_position.text_document.uri)
    {
        for range in resolver::references_in_text(&doc.text, &name) {
            locations.push(Location {
                uri: params.text_document_position.text_document.uri.clone(),
                range,
            });
        }
    }
    for (uri, text) in project_files(&root) {
        if ctx.documents.contains_key(&uri) {
            continue;
        }
        for range in resolver::references_in_text(&text, &name) {
            locations.push(Location {
                uri: uri.clone(),
                range,
            });
        }
    }
    serde_json::to_value(locations)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

pub fn prepare_rename(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PrepareParams {
        text_document: lsp_types::TextDocumentIdentifier,
        position: Position,
    }
    let params: PrepareParams = parse(params)?;
    let uri = params.text_document.uri;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
    let Some((name, range)) = resolver::identifier_at(
        &doc.text,
        tree,
        params.position.line,
        params.position.character,
    ) else {
        return Ok(None);
    };
    let result = PrepareRenameResponse::RangeWithPlaceholder {
        range,
        placeholder: name,
    };
    serde_json::to_value(result)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

pub fn rename(ctx: &ServerContext, params: Option<Value>) -> Result<Option<Value>, ResponseError> {
    let params: RenameParams = parse(params)?;
    let Some(name) = identifier_from_params(ctx, &params.text_document_position) else {
        return Ok(None);
    };
    let root = ctx
        .root_uri
        .clone()
        .or_else(|| ctx.workspace_folders.first().cloned())
        .unwrap_or_else(|| params.text_document_position.text_document.uri.clone());
    #[allow(clippy::mutable_key_type)]
    let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();
    if let Some(doc) = ctx
        .documents
        .get(&params.text_document_position.text_document.uri)
    {
        let edits = resolver::references_in_text(&doc.text, &name)
            .into_iter()
            .map(|range| TextEdit {
                range,
                new_text: params.new_name.clone(),
            })
            .collect::<Vec<_>>();
        if !edits.is_empty() {
            changes.insert(
                params.text_document_position.text_document.uri.clone(),
                edits,
            );
        }
    }
    for (uri, text) in project_files(&root) {
        if ctx.documents.contains_key(&uri) {
            continue;
        }
        let edits = resolver::references_in_text(&text, &name)
            .into_iter()
            .map(|range| TextEdit {
                range,
                new_text: params.new_name.clone(),
            })
            .collect::<Vec<_>>();
        if !edits.is_empty() {
            changes.insert(uri, edits);
        }
    }
    let edit = WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    };
    serde_json::to_value(edit)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}
