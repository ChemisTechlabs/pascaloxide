use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionList, CompletionParams, DocumentHighlight,
    DocumentHighlightKind, DocumentHighlightParams, Hover, HoverContents, HoverParams,
    MarkupContent, MarkupKind, Position, Range,
};
use serde_json::Value;

use crate::lsp::jsonrpc::ResponseError;
use crate::semantic::resolver;
use crate::server::context::ServerContext;

fn parse<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, ResponseError> {
    serde_json::from_value(params.unwrap_or(Value::Null))
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))
}

fn goto_target(ctx: &ServerContext, params: Option<Value>) -> Result<Option<Value>, ResponseError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GotoParams {
        text_document: lsp_types::TextDocumentIdentifier,
        position: Position,
    }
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
    let Some(loc) = resolver::find_declaration(ctx, &uri, &name) else {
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
    goto_target(ctx, params)
}

pub fn declaration(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    goto_target(ctx, params)
}

pub fn implementation(
    ctx: &ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    goto_target(ctx, params)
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
    let value = format!("```pascal\n{name}\n```");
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
    let Some(tree) = &doc.tree else {
        return Ok(None);
    };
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
    let mut items: Vec<CompletionItem> = Vec::new();
    let mut push = |name: String, kind: CompletionItemKind, detail: Option<String>| {
        let mut item = CompletionItem {
            label: name.clone(),
            kind: Some(kind),
            detail,
            sort_text: Some(format!("{:06}", items.len())),
            ..Default::default()
        };
        if ctx.settings.insert_completions_as_snippets {
            item.insert_text = Some(name.clone());
            item.insert_text_format = Some(lsp_types::InsertTextFormat::SNIPPET);
        }
        items.push(item);
    };
    for (name, _) in resolver::collect_identifiers(&doc.text, tree) {
        if name.to_lowercase().starts_with(&prefix.to_lowercase())
            && name.to_lowercase() != prefix.to_lowercase()
        {
            push(name, CompletionItemKind::VARIABLE, None);
        }
    }
    if !ctx.settings.ignore_text_completions {
        for kw in KEYWORDS {
            if kw.starts_with(&prefix.to_lowercase()) {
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
