use std::io::Write;

use lsp_types::{
    Diagnostic, DiagnosticSeverity, MessageType, NumberOrString, Position,
    PublishDiagnosticsParams, Range, Uri,
};
use serde_json::Value;
use tree_sitter::{Node, Tree};

use crate::lsp::transport::Transport;
use crate::pascal::parse;
use crate::semantic::{resolver, units::UnitCache};
use crate::server::context::ServerContext;

/// Rust/cargo-style display path: relative to the workspace root when the
/// file is under it (longest matching root wins), absolute path otherwise.
fn display_path(ctx: &ServerContext, uri: &Uri) -> String {
    let path = uri.path().as_str();
    let mut roots: Vec<&str> = ctx
        .workspace_folders
        .iter()
        .map(|u| u.path().as_str())
        .collect();
    if let Some(root) = &ctx.root_uri {
        roots.push(root.path().as_str());
    }
    let mut best: Option<(&str, usize)> = None;
    for root in roots {
        let root = root.trim_end_matches('/');
        if let Some(rest) = path.strip_prefix(root).and_then(|r| r.strip_prefix('/'))
            && best.is_none_or(|(_, len)| root.len() > len)
        {
            best = Some((rest, root.len()));
        }
    }
    match best {
        Some((rest, _)) => rest.to_string(),
        None => path.to_string(),
    }
}

pub fn check_and_publish<R: std::io::Read, W: Write>(
    ctx: &mut ServerContext,
    transport: &mut Transport<R, W>,
    uri: &Uri,
) {
    if !ctx.settings.check_syntax {
        return;
    }
    let file = display_path(ctx, uri);
    let (text, tree, errors) = {
        let Some(doc) = ctx.documents.get_mut(uri) else {
            return;
        };
        doc.reparse();
        let (_, errors) = parse::parse(&doc.text);
        (doc.text.clone(), doc.tree.clone(), errors)
    };
    let mut diagnostics: Vec<Diagnostic> = errors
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
    if let Some(tree) = &tree {
        diagnostics.extend(unused_unit_warnings(&file, &text, tree));
        // Undeclared-identifier check only on a clean parse.
        if errors.is_empty() {
            diagnostics.extend(undeclared_identifier_warnings(ctx, uri, &file, &text, tree));
        }
    }
    for e in &errors {
        eprintln!(
            "Syntax Error -> {}({},{}) : {}",
            file, e.line, e.col, e.message
        );
    }
    if ctx.settings.show_syntax_errors && !errors.is_empty() {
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

/// Byte spans of the `uses` clause(s) (`declUses` nodes), so the units'
/// own mentions can be told apart from uses in the rest of the file.
fn decl_uses_spans(node: Node, spans: &mut Vec<(usize, usize)>) {
    if node.kind() == "declUses" {
        spans.push((node.start_byte(), node.end_byte()));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        decl_uses_spans(child, spans);
    }
}

fn offset_in_spans(spans: &[(usize, usize)], offset: usize) -> bool {
    spans.iter().any(|(s, e)| offset >= *s && offset < *e)
}

/// WARNING diagnostics (severity 2, code 2) for units named in the uses
/// clause whose identifier never appears in the rest of the file text.
fn unused_unit_warnings(file: &str, text: &str, tree: &Tree) -> Vec<Diagnostic> {
    let mut spans = Vec::new();
    decl_uses_spans(tree.root_node(), &mut spans);
    let mut out = Vec::new();
    for unit in UnitCache::uses_of(tree, text) {
        let refs = resolver::references_in_text(text, &unit);
        let is_used = refs
            .iter()
            .any(|r| !offset_in_spans(&spans, resolver::position_to_offset(text, r.start)));
        if is_used {
            continue;
        }
        // Point at the unit's mention in the uses clause itself.
        let range = refs
            .iter()
            .find(|r| offset_in_spans(&spans, resolver::position_to_offset(text, r.start)))
            .or_else(|| refs.first())
            .copied();
        let Some(range) = range else {
            continue;
        };
        out.push(Diagnostic {
            range,
            severity: Some(DiagnosticSeverity::WARNING),
            code: Some(NumberOrString::Number(2)),
            source: Some("pascaloxide".to_string()),
            message: format!(
                "{}({},{}) : Unit \"{}\" not used",
                file, range.start.line, range.start.character, unit
            ),
            ..Default::default()
        });
    }
    out
}

/// Names that are always in scope without a local declaration: implicit
/// routine results, `Self`, and the compiler built-in types.
const BUILTIN_NAMES: &[&str] = &[
    "result",
    "self",
    "integer",
    "string",
    "boolean",
    "char",
    "byte",
    "word",
    "dword",
    "cardinal",
    "longint",
    "longword",
    "int64",
    "qword",
    "nativeint",
    "nativeuint",
    "single",
    "double",
    "real",
    "extended",
    "currency",
    "pointer",
    "pchar",
    "widechar",
    "ansistring",
    "shortstring",
    "widestring",
    "variant",
];

/// Cap on uses-clause units scanned for exported names, to bound the check.
const MAX_UNITS_FOR_VISIBILITY: usize = 64;

/// WARNING diagnostics (severity 2, code 3) for identifiers used in the file
/// that are neither declared locally nor exported by a directly used unit.
/// Runs only on a clean parse. Member accesses (`Obj.Field`), module names
/// (`program X`, uses-clause units) and the declaring occurrences themselves
/// are not uses.
fn undeclared_identifier_warnings(
    ctx: &ServerContext,
    uri: &Uri,
    file: &str,
    text: &str,
    tree: &Tree,
) -> Vec<Diagnostic> {
    use crate::semantic::symbols;

    let mut declared: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut decl_name_ranges: Vec<Range> = Vec::new();
    let mut flat = Vec::new();
    symbols::flatten(&symbols::extract(text, tree), &mut flat);
    for d in &flat {
        declared.insert(d.name.to_lowercase());
        decl_name_ranges.push(d.selection_range);
    }
    for b in BUILTIN_NAMES {
        declared.insert(b.to_string());
    }
    // Units named in the uses clause are in scope as qualifiers (`Bar.Baz`).
    for unit in UnitCache::uses_of(tree, text) {
        declared.insert(unit.to_lowercase());
    }

    // Names exported by directly used units (search paths, PLAN.md §5).
    let mut cache = resolver::unit_cache(ctx);
    for path in cache
        .resolve_uses(tree, text)
        .into_iter()
        .take(MAX_UNITS_FOR_VISIBILITY)
    {
        let unit_text = cache.text(&path).map(str::to_string);
        if let (Some(unit_text), Some((unit_tree, _))) = (unit_text, cache.load(&path)) {
            let mut unit_flat = Vec::new();
            symbols::flatten(&symbols::extract(&unit_text, unit_tree), &mut unit_flat);
            for d in unit_flat {
                declared.insert(d.name.to_lowercase());
            }
        }
    }

    let mut uses_spans = Vec::new();
    decl_uses_spans(tree.root_node(), &mut uses_spans);
    let in_spans = |spans: &[(usize, usize)], offset: usize| {
        spans.iter().any(|(s, e)| offset >= *s && offset < *e)
    };
    let in_range = |ranges: &[Range], line: u32, col: u32| {
        ranges.iter().any(|r| {
            (r.start.line, r.start.character) <= (line, col)
                && (line, col) < (r.end.line, r.end.character)
        })
    };

    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
        if node.kind() != "identifier" {
            continue;
        }
        let Some(parent) = node.parent() else {
            continue;
        };
        // moduleName of `program X;` / uses clause entries.
        if parent.kind() == "moduleName" {
            continue;
        }
        let offset = node.start_byte();
        if in_spans(&uses_spans, offset) {
            continue;
        }
        let pos = node.start_position();
        let (line, col) = (pos.row as u32, pos.column as u32);
        // The declaring occurrence itself.
        if in_range(&decl_name_ranges, line, col) {
            continue;
        }
        // Member access: rhs of `exprDot` (`Obj.Field`).
        if parent.kind() == "exprDot"
            && node
                .prev_named_sibling()
                .map(|s| s.kind() == "kDot")
                .unwrap_or(false)
        {
            continue;
        }
        let name = &text[node.byte_range()];
        if declared.contains(&name.to_lowercase()) {
            continue;
        }
        let end = node.end_position();
        out.push(Diagnostic {
            range: Range {
                start: Position {
                    line,
                    character: col,
                },
                end: Position {
                    line: end.row as u32,
                    character: end.column as u32,
                },
            },
            severity: Some(DiagnosticSeverity::WARNING),
            code: Some(NumberOrString::Number(3)),
            source: Some("pascaloxide".to_string()),
            message: format!(
                "{}({},{}) : Identifier \"{}\" is not declared",
                file, line, col, name
            ),
            ..Default::default()
        });
    }
    let _ = uri;
    out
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
