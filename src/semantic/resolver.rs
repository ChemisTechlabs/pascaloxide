use lsp_types::{Location, Position, Range, SymbolKind, Uri};
use tree_sitter::{Node, Point, Tree};

use crate::semantic::symbols;
use crate::server::context::ServerContext;

pub fn point_of(line: u32, character: u32) -> Point {
    Point {
        row: line as usize,
        column: character as usize,
    }
}

pub fn range_of_point_span(node: Node) -> Range {
    let start = node.start_position();
    let end = node.end_position();
    Range {
        start: Position {
            line: start.row as u32,
            character: start.column as u32,
        },
        end: Position {
            line: end.row as u32,
            character: end.column as u32,
        },
    }
}

pub fn identifier_at(
    text: &str,
    tree: &Tree,
    line: u32,
    character: u32,
) -> Option<(String, Range)> {
    let point = point_of(line, character);
    let mut node = tree.root_node().descendant_for_point_range(point, point)?;
    loop {
        if node.kind() == "identifier" || node.kind() == "genericDot" {
            return Some((
                node.utf8_text(text.as_bytes()).unwrap_or("").to_string(),
                range_of_point_span(node),
            ));
        }
        if node.kind() == "root" || node.parent().is_none() {
            return None;
        }
        node = node.parent()?;
    }
}

pub fn find_declaration(ctx: &ServerContext, uri: &Uri, name: &str) -> Option<Location> {
    if let Some(doc) = ctx.documents.get(uri)
        && let Some(tree) = &doc.tree
    {
        for sym in symbols::flat_symbols(uri, &doc.text, tree) {
            if sym.name.eq_ignore_ascii_case(name) {
                return Some(sym.location);
            }
        }
    }
    for folder in &ctx.workspace_folders {
        let path = std::path::PathBuf::from(folder.path().as_str());
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if !entry_path.is_file() {
                continue;
            }
            let Some(fname) = entry_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !["pas", "pp", "p", "inc", "lpr", "dpr"]
                .iter()
                .any(|ext| fname.ends_with(&format!(".{ext}")))
            {
                continue;
            }
            if Some(entry_path.as_path()) == Some(std::path::Path::new(uri.path().as_str())) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&entry_path) else {
                continue;
            };
            let (tree, _) = crate::pascal::parse::parse(&text);
            let Ok(furi) = format!("file://{}", entry_path.display()).parse::<Uri>() else {
                continue;
            };
            for sym in symbols::flat_symbols(&furi, &text, &tree) {
                if sym.name.eq_ignore_ascii_case(name) {
                    return Some(sym.location);
                }
            }
        }
    }
    None
}

pub fn collect_identifiers(text: &str, tree: &Tree) -> Vec<(String, SymbolKind)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    collect_from(tree.root_node(), text, &mut out, &mut seen);
    out
}

fn collect_from(
    node: Node,
    text: &str,
    out: &mut Vec<(String, SymbolKind)>,
    seen: &mut std::collections::HashSet<String>,
) {
    if (node.kind() == "identifier" || node.kind() == "genericDot")
        && let Ok(name) = node.utf8_text(text.as_bytes())
    {
        let key = name.to_lowercase();
        if seen.insert(key) {
            out.push((name.to_string(), SymbolKind::VARIABLE));
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_from(child, text, out, seen);
    }
}

pub fn references_in_text(text: &str, name: &str) -> Vec<Range> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let needle = name.as_bytes();
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let after_ok =
                i + needle.len() == bytes.len() || !is_ident_char(bytes[i + needle.len()]);
            if before_ok && after_ok {
                let start = offset_to_position(text, i);
                let end = offset_to_position(text, i + needle.len());
                out.push(Range { start, end });
            }
            i += needle.len();
        } else {
            i += 1;
        }
    }
    out
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub fn offset_to_position(text: &str, offset: usize) -> Position {
    let mut line = 0u32;
    let mut col = 0u32;
    for (i, c) in text.char_indices() {
        if i >= offset {
            break;
        }
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    Position {
        line,
        character: col,
    }
}
