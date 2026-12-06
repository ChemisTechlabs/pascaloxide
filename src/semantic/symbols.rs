use lsp_types::{DocumentSymbol, Location, Position, Range, SymbolInformation, SymbolKind, Uri};
use tree_sitter::{Node, Tree};

fn range_of(node: Node) -> Range {
    let start = node.start_position();
    let mut end = node.end_position();
    if node.kind() == "declSection" && end.row > 0 {
        end.row -= 1;
    }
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

fn node_text<'a>(node: Node, text: &'a str) -> &'a str {
    &text[node.byte_range()]
}

fn names_of(node: Node, text: &str) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(field) = node.child_by_field_name("name") {
        let mut cursor = field.walk();
        for child in field.children(&mut cursor) {
            if child.kind() == "identifier" || child.kind() == "genericDot" {
                names.push(node_text(child, text).to_string());
            }
        }
        if names.is_empty() {
            names.push(node_text(field, text).to_string());
        }
    }
    names
}

#[allow(deprecated)]
fn make_symbol(
    name: String,
    kind: SymbolKind,
    range: Range,
    children: Option<Vec<DocumentSymbol>>,
) -> DocumentSymbol {
    DocumentSymbol {
        name,
        detail: None,
        kind,
        tags: None,
        deprecated: None,
        range,
        selection_range: range,
        children,
    }
}

fn type_kind(node: Node) -> SymbolKind {
    let type_node = node
        .child_by_field_name("type")
        .map(|t| t.child(0).unwrap_or(t));
    match type_node.map(|t| t.kind()) {
        Some("declClass") | Some("declHelper") => SymbolKind::CLASS,
        Some("declIntf") => SymbolKind::INTERFACE,
        Some("declEnum") | Some("declSet") => SymbolKind::ENUM,
        Some("declProcRef") => SymbolKind::FUNCTION,
        _ => SymbolKind::STRUCT,
    }
}

fn collect(node: Node, text: &str, out: &mut Vec<DocumentSymbol>, in_class: bool) {
    match node.kind() {
        "declType" => {
            let kind = type_kind(node);
            for name in names_of(node, text) {
                let mut children = Vec::new();
                if let Some(type_node) = node.child_by_field_name("type") {
                    let mut cursor = type_node.walk();
                    for child in type_node.children(&mut cursor) {
                        collect(child, text, &mut children, true);
                    }
                }
                out.push(make_symbol(
                    name,
                    kind,
                    range_of(node),
                    if children.is_empty() {
                        None
                    } else {
                        Some(children)
                    },
                ));
            }
        }
        "declProc" => {
            let kind = if in_class {
                SymbolKind::METHOD
            } else {
                SymbolKind::FUNCTION
            };
            for name in names_of(node, text) {
                out.push(make_symbol(name, kind, range_of(node), None));
            }
        }
        "declProp" => {
            for name in names_of(node, text) {
                out.push(make_symbol(
                    name,
                    SymbolKind::PROPERTY,
                    range_of(node),
                    None,
                ));
            }
        }
        "declField" => {
            for name in names_of(node, text) {
                out.push(make_symbol(name, SymbolKind::FIELD, range_of(node), None));
            }
        }
        "declVar" => {
            let kind = if in_class {
                SymbolKind::FIELD
            } else {
                SymbolKind::VARIABLE
            };
            for name in names_of(node, text) {
                out.push(make_symbol(name, kind, range_of(node), None));
            }
        }
        "declConst" => {
            for name in names_of(node, text) {
                out.push(make_symbol(
                    name,
                    SymbolKind::CONSTANT,
                    range_of(node),
                    None,
                ));
            }
        }
        "declEnumValue" => {
            for name in names_of(node, text) {
                out.push(make_symbol(
                    name,
                    SymbolKind::ENUM_MEMBER,
                    range_of(node),
                    None,
                ));
            }
        }
        "declSection" => {
            let mut children = Vec::new();
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect(child, text, &mut children, in_class);
            }
            out.push(make_symbol(
                node_text(node, text).to_string(),
                SymbolKind::NAMESPACE,
                range_of(node),
                if children.is_empty() {
                    None
                } else {
                    Some(children)
                },
            ));
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect(child, text, out, in_class);
            }
        }
    }
}

pub fn document_symbols(text: &str, tree: &Tree) -> Vec<DocumentSymbol> {
    let mut out = Vec::new();
    let mut cursor = tree.root_node().walk();
    for child in tree.root_node().children(&mut cursor) {
        collect(child, text, &mut out, false);
    }
    out
}

#[allow(deprecated)]
fn flatten(
    uri: &Uri,
    symbols: &[DocumentSymbol],
    container: Option<String>,
    out: &mut Vec<SymbolInformation>,
) {
    for sym in symbols {
        out.push(SymbolInformation {
            name: sym.name.clone(),
            kind: sym.kind,
            tags: sym.tags.clone(),
            deprecated: None,
            location: Location {
                uri: uri.clone(),
                range: sym.range,
            },
            container_name: container.clone(),
        });
        if let Some(children) = &sym.children {
            flatten(uri, children, Some(sym.name.clone()), out);
        }
    }
}

pub fn flat_symbols(uri: &Uri, text: &str, tree: &Tree) -> Vec<SymbolInformation> {
    let mut out = Vec::new();
    flatten(uri, &document_symbols(text, tree), None, &mut out);
    out
}
