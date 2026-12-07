use std::collections::HashSet;

use tree_sitter::{Node, Parser, Tree};

pub const MAX_ERROR_COUNT: usize = 50;

/// Longest run of source characters embedded in an error message before it
/// is truncated (an ellipsis is appended when truncation happens).
const MAX_SNIPPET_CHARS: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

pub fn language() -> tree_sitter::Language {
    tree_sitter_pascal::LANGUAGE.into()
}

pub fn parse(text: &str) -> (Tree, Vec<ParseError>) {
    let mut parser = Parser::new();
    parser
        .set_language(&language())
        .expect("pascal grammar must load");
    let tree = parser.parse(text, None).expect("parsing is infallible");
    let mut errors = Vec::new();
    let mut seen = HashSet::new();
    collect_errors(tree.root_node(), text.as_bytes(), &mut seen, &mut errors);
    errors.truncate(MAX_ERROR_COUNT);
    (tree, errors)
}

/// One-line snippet of `text` for an error message: whitespace is collapsed,
/// the result is trimmed, and anything past [`MAX_SNIPPET_CHARS`] characters
/// is cut off with an ellipsis.
fn snippet(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_SNIPPET_CHARS {
        collapsed
    } else {
        let mut truncated: String = collapsed.chars().take(MAX_SNIPPET_CHARS).collect();
        truncated.push('…');
        truncated
    }
}

/// Human-readable name for a missing node's kind: `kEnd` reads as `end`,
/// `identifier` as `an identifier`, and any other kind just loses its
/// leading `k` (`kBegin` -> `Begin`, `.` -> `.`).
fn human_kind(kind: &str) -> String {
    match kind {
        "kEnd" => "end".to_string(),
        "identifier" => "an identifier".to_string(),
        _ => kind.strip_prefix('k').unwrap_or(kind).to_string(),
    }
}

fn collect_errors(
    node: Node,
    source: &[u8],
    seen: &mut HashSet<(usize, usize)>,
    errors: &mut Vec<ParseError>,
) {
    let line = node.start_position().row;
    let col = node.start_position().column;
    if node.is_missing() {
        push_error(
            errors,
            seen,
            line,
            col,
            format!("expected {}", human_kind(node.kind())),
        );
    } else if node.is_error() {
        let message = match node.named_child(0) {
            Some(child) => format!(
                "unexpected {} '{}'",
                child.kind(),
                snippet(child.utf8_text(source).unwrap_or_default())
            ),
            None => format!(
                "syntax error near '{}'",
                snippet(node.utf8_text(source).unwrap_or_default())
            ),
        };
        push_error(errors, seen, line, col, message);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_errors(child, source, seen, errors);
    }
}

/// Record an error, skipping it when another error already sits at the same
/// (line, col) so callers never see duplicate positions.
fn push_error(
    errors: &mut Vec<ParseError>,
    seen: &mut HashSet<(usize, usize)>,
    line: usize,
    col: usize,
    message: String,
) {
    if seen.insert((line, col)) {
        errors.push(ParseError { line, col, message });
    }
}
