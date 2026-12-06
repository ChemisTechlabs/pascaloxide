//! Find references / rename (PLAN.md §5, PasLS References equivalent).
//!
//! Root = the `program` setting else the current document; the file set is
//! the declaration file + the start file + a recursive glob of
//! `*.pas`/`*.pp`/`*.p` over the project path (effective workspace folders,
//! the program's directory, and the config's project files), skipping
//! ignored dirs. Rename emits per-file changes with per-identifier 0-based
//! ranges and no newName validation (pasls parity).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lsp_types::{
    Location, Position, PrepareRenameResponse, ReferenceParams, RenameParams, TextEdit, Uri,
    WorkspaceEdit,
};
use serde_json::Value;

use crate::config::paths::is_ignored_dir;
use crate::lsp::jsonrpc::ResponseError;
use crate::semantic::resolver;
use crate::server::context::ServerContext;

fn parse<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, ResponseError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))
}

fn is_project_source(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let e = e.to_lowercase();
            e == "pas" || e == "pp" || e == "p"
        })
        .unwrap_or(false)
}

fn collect_glob(dir: &Path, seen: &mut HashSet<PathBuf>, out: &mut Vec<(Uri, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if is_ignored_dir(&name) {
                continue;
            }
            collect_glob(&path, seen, out);
        } else if is_project_source(&path) && seen.insert(path.clone()) {
            push_file(&path, out);
        }
    }
}

fn push_file(path: &Path, out: &mut Vec<(Uri, String)>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    if let Some(uri) = resolver::uri_for_path(path) {
        out.push((uri, text));
    }
}

fn push_uri(uri: &Uri, seen: &mut HashSet<PathBuf>, out: &mut Vec<(Uri, String)>) {
    let path = PathBuf::from(uri.path().as_str());
    if seen.insert(path.clone()) {
        push_file(&path, out);
    }
}

/// The file set: declaration file + start file + recursive glob over the
/// project path (effective workspace folders, the `program` root, and the
/// config's project files). Open documents contribute their in-memory text.
fn file_set(ctx: &ServerContext, start_uri: &Uri, decl_uri: Option<&Uri>) -> Vec<(Uri, String)> {
    let mut out: Vec<(Uri, String)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    // Declaration file first, then the start file; open docs use in-memory
    // text and mark their path as seen so the disk scan skips them.
    for uri in [decl_uri, Some(start_uri)].into_iter().flatten() {
        if let Some(doc) = ctx.documents.get(uri) {
            seen.insert(PathBuf::from(uri.path().as_str()));
            out.push((uri.clone(), doc.text.clone()));
        } else {
            push_uri(uri, &mut seen, &mut out);
        }
    }
    // Recursive glob over the effective workspace folders.
    for folder in ctx.effective_workspace_folders() {
        collect_glob(Path::new(folder.path().as_str()), &mut seen, &mut out);
    }
    // Root = `program` setting else the current document: glob its directory.
    let root_dir: Option<PathBuf> = if !ctx.settings.program.is_empty() {
        let p = PathBuf::from(&ctx.settings.program);
        Some(if p.is_dir() {
            p
        } else {
            p.parent().map(Path::to_path_buf).unwrap_or(p)
        })
    } else {
        PathBuf::from(start_uri.path().as_str())
            .parent()
            .map(Path::to_path_buf)
    };
    if let Some(dir) = root_dir {
        collect_glob(&dir, &mut seen, &mut out);
    }
    // Project files from config discovery.
    for path in &ctx.config.project_files {
        if seen.insert(path.clone()) {
            push_file(path, &mut out);
        }
    }
    out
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
    let start_uri = params.text_document_position.text_document.uri.clone();
    let Some(name) = identifier_from_params(ctx, &params.text_document_position) else {
        return Ok(None);
    };
    let decl_uri = resolver::find_declaration(ctx, &start_uri, &name).map(|l| l.uri);
    let mut locations = Vec::new();
    for (uri, text) in file_set(ctx, &start_uri, decl_uri.as_ref()) {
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
    let start_uri = params.text_document_position.text_document.uri.clone();
    let Some(name) = identifier_from_params(ctx, &params.text_document_position) else {
        return Ok(None);
    };
    let decl_uri = resolver::find_declaration(ctx, &start_uri, &name).map(|l| l.uri);
    #[allow(clippy::mutable_key_type)]
    let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();
    for (uri, text) in file_set(ctx, &start_uri, decl_uri.as_ref()) {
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
