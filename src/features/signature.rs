//! `textDocument/signatureHelp` handler (PasLS `FindCodeContext` equivalent)
//! over the tree-sitter AST.
//!
//! Given a textDocument+position, find the enclosing call (an `exprCall`
//! node — entity plus parenthesized argument list — walking up from the
//! node at the cursor, cf. `resolver::identifier_at`), take the callee
//! name, count the top-level commas in the argument list before the cursor
//! (that is `ParameterIndex`), look the callee declaration up in the
//! current document or the workspace (`resolver::find_declaration`), and
//! answer with a single `SignatureInformation` built from the
//! `declProc` header. Quirks per PLAN.md §6.4: `activeSignature = 0` and
//! `activeParameter = ParameterIndex - 1`, unclamped (never clamped to
//! `parameters.len()`).

use lsp_types::{
    ParameterInformation, ParameterLabel, Position, SignatureHelp, SignatureHelpParams,
    SignatureInformation, Uri,
};
use serde_json::Value;
use tree_sitter::{Node, Point, Tree};

use crate::lsp::jsonrpc::ResponseError;
use crate::semantic::resolver;
use crate::server::context::ServerContext;

fn parse<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, ResponseError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))
}

pub fn signature_help(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    let params: SignatureHelpParams = parse(params)?;
    let uri = params.text_document_position_params.text_document.uri;
    let pos = params.text_document_position_params.position;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
    let Some(help) = find_code_context(ctx, &uri, &doc.text, tree, pos) else {
        return Ok(None);
    };
    serde_json::to_value(help)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

fn point_key(p: Point) -> (usize, usize) {
    (p.row, p.column)
}

/// Find the enclosing call and build the SignatureHelp for it.
fn find_code_context(
    ctx: &ServerContext,
    uri: &Uri,
    text: &str,
    tree: &Tree,
    pos: Position,
) -> Option<SignatureHelp> {
    let point = resolver::point_of(pos.line, pos.character);
    // Start at the node covering the cursor (the same descent
    // `resolver::identifier_at` performs) and walk up to the nearest
    // `exprCall` whose parenthesized argument list contains the cursor.
    let mut node = tree.root_node().descendant_for_point_range(point, point)?;
    let call = loop {
        if node.kind() == "exprCall"
            && let Some(entity) = node.child_by_field_name("entity")
            && point_key(point) >= point_key(entity.end_position())
            && point_key(point) <= point_key(node.end_position())
        {
            break node;
        }
        node = node.parent()?;
    };
    let entity = call.child_by_field_name("entity")?;
    let callee = callee_name(entity, text)?;
    // ParameterIndex: top-level commas in the argument list before the cursor.
    let mut param_index = 0u32;
    if let Some(args) = call.child_by_field_name("args") {
        let mut cursor = args.walk();
        for child in args.children(&mut cursor) {
            if child.kind() == "," && point_key(child.end_position()) <= point_key(point) {
                param_index += 1;
            }
        }
    }
    // Find the callee declaration in the current doc or the workspace.
    let loc = resolver::find_declaration(ctx, uri, &callee)?;
    let start = resolver::point_of(loc.range.start.line, loc.range.start.character);
    let (decl_text, decl_tree) = if let Some(doc) = ctx.documents.get(&loc.uri) {
        (doc.text.clone(), doc.tree.clone()?)
    } else {
        let path = std::path::PathBuf::from(loc.uri.path().as_str());
        let text = std::fs::read_to_string(&path).ok()?;
        let (tree, _) = crate::pascal::parse::parse(&text);
        (text, tree)
    };
    let decl = find_decl_proc(decl_tree.root_node(), &decl_text, &callee, start)?;
    let label = decl_text[decl.byte_range()]
        .trim()
        .trim_end_matches(';')
        .trim_end()
        .to_string();
    let mut parameters = Vec::new();
    if let Some(args) = decl.child_by_field_name("args") {
        let mut cursor = args.walk();
        for child in args.children(&mut cursor) {
            if child.kind() == "declArg" {
                parameters.push(ParameterInformation {
                    label: ParameterLabel::Simple(decl_text[child.byte_range()].trim().to_string()),
                    documentation: None,
                });
            }
        }
    }
    Some(SignatureHelp {
        signatures: vec![SignatureInformation {
            label,
            documentation: None,
            parameters: Some(parameters),
            active_parameter: None,
        }],
        active_signature: Some(0),
        // PLAN.md §6.4: activeParameter = ParameterIndex - 1, unclamped
        // (never clamped to parameters.len()); the wrapping cast mirrors
        // the unclamped pasls integer arithmetic.
        active_parameter: Some((param_index as i64 - 1) as u32),
    })
}

/// The callee name of a call entity: the last component of a dotted path,
/// or the plain identifier text.
fn callee_name(node: Node, text: &str) -> Option<String> {
    match node.kind() {
        "exprDot" | "genericDot" => callee_name(node.child_by_field_name("rhs")?, text),
        _ => node.utf8_text(text.as_bytes()).ok().map(|s| s.to_string()),
    }
}

/// Locate the `declProc` node for `name` starting at `start` in `tree`.
fn find_decl_proc<'t>(node: Node<'t>, text: &str, name: &str, start: Point) -> Option<Node<'t>> {
    if node.kind() == "declProc"
        && let Some(name_node) = node.child_by_field_name("name")
        && let Ok(node_name) = name_node.utf8_text(text.as_bytes())
        && node_name.eq_ignore_ascii_case(name)
        && node.start_position() == start
    {
        return Some(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(found) = find_decl_proc(child, text, name, start) {
            return Some(found);
        }
    }
    None
}
