use std::collections::HashMap;

use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionList, CompletionParams, DocumentHighlight,
    DocumentHighlightKind, DocumentHighlightParams, Hover, HoverContents, HoverParams,
    InsertTextFormat, MarkupContent, MarkupKind, Position, Range,
};
use serde_json::Value;

use crate::lsp::jsonrpc::ResponseError;
use crate::semantic::resolver;
use crate::server::context::ServerContext;

fn parse<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, ResponseError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct GotoParams {
    text_document: lsp_types::TextDocumentIdentifier,
    position: Position,
}

enum GotoKind {
    /// FindMainDeclaration: interface / forward declaration.
    Definition,
    /// FindDeclaration: first declaration in scan order.
    Declaration,
    /// JumpToMethod: dotted `Type.Method` in the implementation section.
    Implementation,
}

fn goto_target(
    ctx: &ServerContext,
    params: Option<Value>,
    kind: GotoKind,
) -> Result<Option<Value>, ResponseError> {
    let params: GotoParams = parse(params)?;
    let uri = params.text_document.uri;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
    let Some((name, _)) = resolver::identifier_at(
        &doc.text,
        tree,
        params.position.line,
        params.position.character,
    ) else {
        return Ok(None);
    };
    let loc = match kind {
        GotoKind::Definition => resolver::find_main_declaration(ctx, &uri, &name),
        GotoKind::Declaration => resolver::find_declaration(ctx, &uri, &name),
        GotoKind::Implementation => resolver::jump_to_method(ctx, &uri, &name),
    };
    let Some(loc) = loc else {
        return Ok(None);
    };
    serde_json::to_value(loc)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

pub fn definition(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    goto_target(ctx, params, GotoKind::Definition)
}

pub fn declaration(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    goto_target(ctx, params, GotoKind::Declaration)
}

pub fn implementation(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    goto_target(ctx, params, GotoKind::Implementation)
}

/// §6.4: Rust-style signature of the declaration a hover hit points at,
/// re-extracted from the hit's own source (`var a, b: Integer = 0;`,
/// `const C: Integer = 42;`, `type TColor = (clRed, clGreen);`; raw slice
/// for other kinds).
fn hit_signature(text: &str, hit: &resolver::DeclHit) -> Option<String> {
    let (tree, _) = crate::pascal::parse::parse(text);
    let mut flat = Vec::new();
    crate::semantic::symbols::flatten(&crate::semantic::symbols::extract(text, &tree), &mut flat);
    flat.into_iter()
        .find(|d| d.range == hit.range && d.name.eq_ignore_ascii_case(&hit.name))
        .map(|d| d.signature)
}

pub fn hover(ctx: &ServerContext, params: Option<Value>) -> Result<Option<Value>, ResponseError> {
    let params: HoverParams = parse(params)?;
    let uri = params.text_document_position_params.text_document.uri;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
    let pos = params.text_document_position_params.position;
    let Some((name, range)) = resolver::identifier_at(&doc.text, tree, pos.line, pos.character)
    else {
        return Ok(None);
    };
    // Smart hint: the declaration's own source text (§6.4).
    let mut hint = name.clone();
    let mut docs = String::new();
    let mut source_file: Option<String> = None;
    if let Some(hit) = resolver::find_declaration_hit(ctx, &uri, &name)
        && let Some(text) = resolver::source_text(ctx, &hit.uri)
    {
        let start = resolver::position_to_offset(&text, hit.range.start);
        let end = resolver::position_to_offset(&text, hit.range.end);
        if let Some(slice) = text.get(start..end) {
            hint = slice.trim().to_string();
        }
        if let Some(signature) = hit_signature(&text, &hit) {
            hint = signature;
        }
        docs = crate::pascal::comments::doc_comments(&text, start);
        source_file = Some(ctx.display_path(&hit.uri));
    }
    // The docs hint carries the full description and the source file; the
    // completion item only shows name + type.
    let mut value = format!("```pascal\n{hint}\n```\n\n---\n{docs}");
    if let Some(f) = source_file {
        value.push_str(&format!("\n\nSource: {f}"));
    }
    let result = Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: Some(range),
    };
    serde_json::to_value(result)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

pub fn document_highlight(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    let params: DocumentHighlightParams = parse(params)?;
    let uri = params.text_document_position_params.text_document.uri;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
    let pos = params.text_document_position_params.position;
    let point = resolver::point_of(pos.line, pos.character);
    let Some(node) = tree.root_node().descendant_for_point_range(point, point) else {
        return Ok(None);
    };
    let is_begin_end = node.kind() == "kBegin" || node.kind() == "kEnd";
    if !is_begin_end {
        return Ok(None);
    }
    let mut stack: Vec<Range> = Vec::new();
    let mut pairs: Vec<(Range, Range)> = Vec::new();
    collect_begin_end(tree.root_node(), &mut stack, &mut pairs);
    for (b, e) in pairs {
        let hit = contains(b, pos) || contains(e, pos);
        if hit && b.start.line != e.start.line {
            let result = vec![
                DocumentHighlight {
                    range: b,
                    kind: Some(DocumentHighlightKind::TEXT),
                },
                DocumentHighlight {
                    range: e,
                    kind: Some(DocumentHighlightKind::TEXT),
                },
            ];
            return serde_json::to_value(result).map(Some).map_err(|e| {
                ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string())
            });
        }
    }
    Ok(None)
}

fn contains(r: Range, p: Position) -> bool {
    (r.start.line, r.start.character) <= (p.line, p.character)
        && (p.line, p.character) <= (r.end.line, r.end.character)
}

fn collect_begin_end(
    node: tree_sitter::Node,
    stack: &mut Vec<Range>,
    pairs: &mut Vec<(Range, Range)>,
) {
    match node.kind() {
        "kBegin" => stack.push(resolver::range_of_point_span(node)),
        "kEnd" => {
            if let Some(b) = stack.pop() {
                pairs.push((b, resolver::range_of_point_span(node)));
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_begin_end(child, stack, pairs);
    }
}

const KEYWORDS: &[&str] = &[
    "begin",
    "end",
    "if",
    "then",
    "else",
    "case",
    "of",
    "for",
    "to",
    "downto",
    "while",
    "do",
    "repeat",
    "until",
    "with",
    "try",
    "except",
    "finally",
    "raise",
    "var",
    "const",
    "type",
    "procedure",
    "function",
    "program",
    "unit",
];

/// §6.3 kind mapping: unit->Module, class/object/helper->Class,
/// record->Struct, interface->Interface, proc->Method if class member else
/// Function, property->Property, var->Field if member else Variable,
/// const->Constant, enum->Enum, enum member->EnumMember, else Keyword.
fn completion_kind(ident: &resolver::Ident) -> CompletionItemKind {
    use lsp_types::SymbolKind as SK;
    if ident.is_unit {
        return CompletionItemKind::MODULE;
    }
    match ident.kind {
        SK::CLASS => CompletionItemKind::CLASS,
        SK::STRUCT => CompletionItemKind::STRUCT,
        SK::INTERFACE => CompletionItemKind::INTERFACE,
        SK::METHOD => CompletionItemKind::METHOD,
        SK::FUNCTION => CompletionItemKind::FUNCTION,
        SK::PROPERTY => CompletionItemKind::PROPERTY,
        SK::FIELD => CompletionItemKind::FIELD,
        SK::VARIABLE => CompletionItemKind::VARIABLE,
        SK::CONSTANT => CompletionItemKind::CONSTANT,
        SK::ENUM => CompletionItemKind::ENUM,
        SK::ENUM_MEMBER => CompletionItemKind::ENUM_MEMBER,
        SK::MODULE => CompletionItemKind::MODULE,
        _ => CompletionItemKind::KEYWORD,
    }
}

pub fn completion(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    let params: CompletionParams = parse(params)?;
    let uri = params.text_document_position.text_document.uri;
    let pos = params.text_document_position.position;
    let Some(doc) = ctx.documents.get(&uri) else {
        return Ok(None);
    };
    if doc.tree.is_none() {
        return Ok(None);
    }
    // Prefix from the identifier start on the current line.
    let line = doc.text.lines().nth(pos.line as usize).unwrap_or("");
    let prefix: String = line
        .chars()
        .take(pos.character as usize)
        .collect::<String>()
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let prefix_lower = prefix.to_lowercase();
    let suffix_overloads = ctx.settings.overload_policy == "Suffix";
    let mut items: Vec<CompletionItem> = Vec::new();
    let mut push = |label: String, kind: CompletionItemKind, detail: Option<String>| {
        let mut item = CompletionItem {
            label: label.clone(),
            kind: Some(kind),
            detail,
            sort_text: Some(format!("{:06}", items.len())),
            ..Default::default()
        };
        if ctx.settings.insert_completions_as_snippets {
            item.insert_text = Some(format!("{label}($0)"));
            item.insert_text_format = Some(InsertTextFormat::SNIPPET);
        }
        items.push(item);
    };
    // Overload duplicates collapsed: first wins, or Suffix per policy.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for ident in resolver::gather_idents(ctx, &uri) {
        if !ident.label.to_lowercase().starts_with(&prefix_lower)
            || ident.label.eq_ignore_ascii_case(&prefix)
        {
            continue;
        }
        let key = ident.label.to_lowercase();
        let n = seen.entry(key).or_insert(0);
        *n += 1;
        let label = if *n > 1 {
            if suffix_overloads {
                format!("{}${}", ident.label, *n - 1)
            } else {
                continue;
            }
        } else {
            ident.label.clone()
        };
        push(label, completion_kind(&ident), Some(ident.detail));
    }
    if !ctx.settings.ignore_text_completions {
        for kw in KEYWORDS {
            if kw.starts_with(&prefix_lower) {
                push(kw.to_string(), CompletionItemKind::KEYWORD, None);
            }
        }
    }
    let mut is_incomplete = false;
    if ctx.settings.maximum_completions >= 0
        && items.len() as i64 > ctx.settings.maximum_completions
    {
        items.truncate(ctx.settings.maximum_completions as usize);
        is_incomplete = true;
    }
    let list = CompletionList {
        is_incomplete,
        items,
    };
    serde_json::to_value(list)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}
