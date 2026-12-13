//! Symbol extraction (documentSymbol / workspaceSymbol, PLAN.md §5,
//! PasLS.Symbols.pas equivalent).
//!
//! `extract` produces a hierarchical `Decl` tree straight from the parse
//! tree; `apply_options` applies the `excludeSymbols` filters and the
//! `overloadPolicy` naming; `document_symbols`/`flat_symbols` render the LSP
//! shapes. The resolver reuses `extract`/`flatten` for goto and completion.

use std::collections::HashMap;

use lsp_types::{DocumentSymbol, Location, Position, Range, SymbolInformation, SymbolKind, Uri};
use tree_sitter::{Node, Tree};

use crate::server::settings::ServerSettings;

/// Which part of a unit a declaration lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Interface,
    Implementation,
    Other,
}

/// A single declaration extracted from a parse tree.
#[derive(Debug, Clone)]
pub struct Decl {
    /// Full name text; method implementations are dotted (`TThing.DoIt`).
    pub name: String,
    /// Name of the immediate container (class/type name), if any.
    pub container: Option<String>,
    pub kind: SymbolKind,
    /// Whole node range (declSection end-row pulled back one line).
    pub range: Range,
    /// Range of the identifier name node within the declaration.
    pub selection_range: Range,
    pub children: Vec<Decl>,
    /// Grammar node kind ("declType", "declProc", "declSection", ...).
    pub node_kind: &'static str,
    pub section: Section,
    /// `forward` / `external` procedure declaration.
    pub is_forward: bool,
    /// Declared inside a class/interface body.
    pub in_class: bool,
    /// declType whose type is a class/object/helper definition.
    pub is_class_def: bool,
    /// Hover signature (§6.4): section keyword + declarator for var/const/type
    /// (`var a, b: Integer = 0;`, `const C: Integer = 42;`,
    /// `type TColor = (clRed, clGreen);`); raw trimmed node slice otherwise.
    pub signature: String,
    /// Declared type text (`Integer` in `var x: Integer;`, return type of a
    /// function), used as the completion `detail`.
    pub type_name: Option<String>,
}

/// Filtering/naming options derived from settings (`excludeSymbols`,
/// `overloadPolicy`).
#[derive(Debug, Clone, Default)]
pub struct SymbolOptions {
    pub exclude_symbols: Vec<String>,
    pub overload_policy: String,
}

impl SymbolOptions {
    pub fn from_settings(settings: &ServerSettings) -> Self {
        Self {
            exclude_symbols: settings.exclude_symbols.clone(),
            overload_policy: settings.overload_policy.clone(),
        }
    }

    /// Valid excludeSymbols keys (PLAN.md §3).
    pub const VALID_KEYS: [&'static str; 7] = [
        "sectionContainers",
        "interfaceMethodDecls",
        "implClassDefs",
        "fields",
        "properties",
        "constants",
        "enumMembers",
    ];

    fn is_excluded(&self, decl: &Decl) -> bool {
        self.exclude_symbols.iter().any(|key| match key.as_str() {
            "sectionContainers" => decl.node_kind == "declSection",
            "interfaceMethodDecls" => {
                decl.node_kind == "declProc" && decl.section == Section::Interface && decl.in_class
            }
            "implClassDefs" => {
                decl.node_kind == "declType"
                    && decl.section == Section::Implementation
                    && decl.is_class_def
            }
            "fields" => {
                decl.node_kind == "declField" || (decl.node_kind == "declVar" && decl.in_class)
            }
            "properties" => decl.node_kind == "declProp",
            "constants" => decl.node_kind == "declConst",
            "enumMembers" => decl.node_kind == "declEnumValue",
            _ => false,
        })
    }
}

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

fn range_of_point_span(node: Node) -> Range {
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

fn node_text<'a>(node: Node, text: &'a str) -> &'a str {
    &text[node.byte_range()]
}

/// Leading section keyword of a declaration node: the keyword children of
/// the parent section node that precede this node (`var` / `class var` /
/// `threadvar` for declVar, `const` / `resourcestring` for declConst, `type`
/// for declType).
fn section_keyword(node: Node, text: &str) -> Option<String> {
    let parent = node.parent()?;
    let mut words: Vec<&str> = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if child.start_byte() >= node.start_byte() {
            break;
        }
        if child.kind().starts_with('k') {
            words.push(node_text(child, text));
        } else {
            break;
        }
    }
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}

/// Hover signature of a declaration node: the section keyword prepended to
/// the raw declarator slice for declVar/declConst/declType (one signature
/// per declarator node when the grammar splits them), raw trimmed slice for
/// everything else.
fn signature_of(node: Node, text: &str) -> String {
    let slice = node_text(node, text).trim();
    match node.kind() {
        "declVar" | "declStaticVar" | "declConst" | "declType" => match section_keyword(node, text)
        {
            Some(keyword) => format!("{keyword} {slice}"),
            None => slice.to_string(),
        },
        _ => slice.to_string(),
    }
}

/// Declared type text of a declaration node: the `type` field (unwrapped from
/// the `type` wrapper when present), trimmed. Return type for declProc.
fn type_text_of(node: Node, text: &str) -> Option<String> {
    let field = node.child_by_field_name("type")?;
    let inner = if field.kind() == "type" {
        field.child(0).unwrap_or(field)
    } else {
        field
    };
    let t = node_text(inner, text).trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// (name, identifier range) pairs of a declaration's `name` field.
fn names_of(node: Node, text: &str) -> Vec<(String, Range)> {
    let mut out = Vec::new();
    if let Some(field) = node.child_by_field_name("name") {
        if field.kind() == "identifier" || field.kind() == "genericDot" {
            out.push((
                node_text(field, text).to_string(),
                range_of_point_span(field),
            ));
        } else {
            let mut cursor = field.walk();
            for child in field.children(&mut cursor) {
                if child.kind() == "identifier" || child.kind() == "genericDot" {
                    out.push((
                        node_text(child, text).to_string(),
                        range_of_point_span(child),
                    ));
                }
            }
            if out.is_empty() {
                out.push((
                    node_text(field, text).to_string(),
                    range_of_point_span(field),
                ));
            }
        }
    }
    out
}

/// The type node of a declType: unwrap the `type` wrapper, but keep direct
/// declClass/declHelper/declIntf nodes intact (their first child is a
/// keyword, not a type).
fn type_node_of(node: Node) -> Option<Node> {
    let field = node.child_by_field_name("type")?;
    if field.kind() == "type" {
        field.child(0).or(Some(field))
    } else {
        Some(field)
    }
}

fn type_kind(node: Node) -> SymbolKind {
    match type_node_of(node).map(|t| t.kind()) {
        Some("declClass") => {
            // `record` also parses as declClass; distinguish by the keyword.
            let is_record = type_node_of(node)
                .and_then(|t| t.child(0))
                .map(|c| c.kind() == "kRecord")
                .unwrap_or(false);
            if is_record {
                SymbolKind::STRUCT
            } else {
                SymbolKind::CLASS
            }
        }
        Some("declHelper") => SymbolKind::CLASS,
        Some("declIntf") => SymbolKind::INTERFACE,
        Some("declEnum") | Some("declSet") => SymbolKind::ENUM,
        Some("declProcRef") => SymbolKind::FUNCTION,
        _ => SymbolKind::STRUCT,
    }
}

fn is_class_def(node: Node) -> bool {
    match type_node_of(node).map(|t| t.kind()) {
        Some("declClass") => type_node_of(node)
            .and_then(|t| t.child(0))
            .map(|c| c.kind() != "kRecord")
            .unwrap_or(true),
        Some("declHelper") | Some("declIntf") => true,
        _ => false,
    }
}

fn is_forward(node: Node) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| c.kind() == "kForward")
}

fn collect(
    node: Node,
    text: &str,
    out: &mut Vec<Decl>,
    container: Option<&str>,
    in_class: bool,
    section: Section,
) {
    let container = container.map(str::to_string);
    let signature = signature_of(node, text);
    let type_name = type_text_of(node, text);
    match node.kind() {
        "declType" => {
            let kind = type_kind(node);
            let class_def = is_class_def(node);
            let member_class = class_def;
            for (name, sel) in names_of(node, text) {
                let mut children = Vec::new();
                if let Some(type_node) = node.child_by_field_name("type") {
                    let mut cursor = type_node.walk();
                    for child in type_node.children(&mut cursor) {
                        collect(
                            child,
                            text,
                            &mut children,
                            Some(&name),
                            member_class,
                            section,
                        );
                    }
                }
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind,
                    range: range_of(node),
                    selection_range: sel,
                    children,
                    node_kind: "declType",
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: class_def,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declProc" => {
            let kind = if in_class {
                SymbolKind::METHOD
            } else {
                SymbolKind::FUNCTION
            };
            // Parameters (declArg under args:) become child decls so hover and
            // goto resolve them; they are filtered out of symbol rendering.
            let mut args = Vec::new();
            if let Some(args_node) = node.child_by_field_name("args") {
                let mut cursor = args_node.walk();
                for child in args_node.children(&mut cursor) {
                    if child.kind() == "declArg" {
                        collect(
                            child,
                            text,
                            &mut args,
                            container.as_deref(),
                            in_class,
                            section,
                        );
                    }
                }
            }
            for (name, sel) in names_of(node, text) {
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind,
                    range: range_of(node),
                    selection_range: sel,
                    children: args.clone(),
                    node_kind: "declProc",
                    section,
                    is_forward: is_forward(node),
                    in_class,
                    is_class_def: false,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declArg" => {
            // Parameter: `A, B: Integer` parses as one declArg with several
            // name fields and a single type that applies to all of them.
            let type_text = type_text_of(node, text);
            let keyword = {
                let mut cursor = node.walk();
                node.children(&mut cursor)
                    .find(|c| c.kind().starts_with('k'))
                    .map(|c| node_text(c, text).to_string())
            };
            let mut name_cursor = node.walk();
            for name_node in node.children_by_field_name("name", &mut name_cursor) {
                let name = node_text(name_node, text).to_string();
                let signature = match (keyword.as_deref(), type_text.as_deref()) {
                    (Some(k), Some(t)) => format!("{k} {name}: {t}"),
                    (None, Some(t)) => format!("{name}: {t}"),
                    (Some(k), None) => format!("{k} {name}"),
                    (None, None) => name.clone(),
                };
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind: SymbolKind::VARIABLE,
                    range: range_of(node),
                    selection_range: range_of_point_span(name_node),
                    children: Vec::new(),
                    node_kind: "declArg",
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: false,
                    signature,
                    type_name: type_text.clone(),
                });
            }
        }
        "declProp" => {
            for (name, sel) in names_of(node, text) {
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind: SymbolKind::PROPERTY,
                    range: range_of(node),
                    selection_range: sel,
                    children: Vec::new(),
                    node_kind: "declProp",
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: false,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declField" => {
            for (name, sel) in names_of(node, text) {
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind: SymbolKind::FIELD,
                    range: range_of(node),
                    selection_range: sel,
                    children: Vec::new(),
                    node_kind: "declField",
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: false,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declVar" | "declStaticVar" => {
            let kind = if in_class {
                SymbolKind::FIELD
            } else {
                SymbolKind::VARIABLE
            };
            for (name, sel) in names_of(node, text) {
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind,
                    range: range_of(node),
                    selection_range: sel,
                    children: Vec::new(),
                    node_kind: if node.kind() == "declStaticVar" {
                        "declStaticVar"
                    } else {
                        "declVar"
                    },
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: false,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declConst" => {
            for (name, sel) in names_of(node, text) {
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind: SymbolKind::CONSTANT,
                    range: range_of(node),
                    selection_range: sel,
                    children: Vec::new(),
                    node_kind: "declConst",
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: false,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declEnumValue" => {
            for (name, sel) in names_of(node, text) {
                out.push(Decl {
                    name,
                    container: container.clone(),
                    kind: SymbolKind::ENUM_MEMBER,
                    range: range_of(node),
                    selection_range: sel,
                    children: Vec::new(),
                    node_kind: "declEnumValue",
                    section,
                    is_forward: false,
                    in_class,
                    is_class_def: false,
                    signature: signature.clone(),
                    type_name: type_name.clone(),
                });
            }
        }
        "declSection" => {
            // Section container (visibility): named by its keyword.
            let name = {
                let mut cursor = node.walk();
                node.children(&mut cursor)
                    .find(|c| c.kind().starts_with('k'))
                    .map(|c| node_text(c, text).to_string())
                    .unwrap_or_else(|| node_text(node, text).to_string())
            };
            let mut children = Vec::new();
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect(
                    child,
                    text,
                    &mut children,
                    container.as_deref(),
                    in_class,
                    section,
                );
            }
            out.push(Decl {
                name,
                container,
                kind: SymbolKind::NAMESPACE,
                range: range_of(node),
                selection_range: range_of(node),
                children,
                node_kind: "declSection",
                section,
                is_forward: false,
                in_class,
                is_class_def: false,
                signature: signature.clone(),
                type_name: type_name.clone(),
            });
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect(child, text, out, container.as_deref(), in_class, section);
            }
        }
    }
}

/// Extract the raw hierarchical declaration tree of a parsed source.
pub fn extract(text: &str, tree: &Tree) -> Vec<Decl> {
    let mut out = Vec::new();
    let mut cursor = tree.root_node().walk();
    for child in tree.root_node().children(&mut cursor) {
        let top_section = match child.kind() {
            "interface" => Section::Interface,
            "implementation" => Section::Implementation,
            _ => Section::Other,
        };
        if matches!(child.kind(), "unit" | "program" | "library") {
            let mut inner = child.walk();
            for sub in child.children(&mut inner) {
                let section = match sub.kind() {
                    "interface" => Section::Interface,
                    "implementation" => Section::Implementation,
                    _ => top_section,
                };
                collect(sub, text, &mut out, None, false, section);
            }
        } else {
            collect(child, text, &mut out, None, false, top_section);
        }
    }
    out
}

/// Apply excludeSymbols filtering and overloadPolicy naming (in place,
/// recursively). Suffix appends `$N` to duplicate names within one level,
/// Ignore drops the extras, anything else (Duplicates/__UNUSED__) keeps all.
pub fn apply_options(decls: &mut Vec<Decl>, opts: &SymbolOptions) {
    for d in decls.iter_mut() {
        apply_options(&mut d.children, opts);
    }
    // Drop excluded decls; excluded section containers splice their children
    // into the parent level so members survive.
    let mut kept: Vec<Decl> = Vec::new();
    for d in decls.drain(..) {
        if opts.is_excluded(&d) {
            if d.node_kind == "declSection" {
                kept.extend(d.children);
            }
        } else {
            kept.push(d);
        }
    }
    *decls = kept;
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut drop: Vec<usize> = Vec::new();
    for (i, d) in decls.iter_mut().enumerate() {
        let key = d.name.to_lowercase();
        let n = counts.entry(key).or_insert(0);
        *n += 1;
        match opts.overload_policy.as_str() {
            "Ignore" => {
                if *n > 1 {
                    drop.push(i);
                }
            }
            "Suffix" if *n > 1 => {
                d.name = format!("{}${}", d.name, *n - 1);
            }
            _ => {}
        }
    }
    for i in drop.into_iter().rev() {
        decls.remove(i);
    }
}

/// Flatten a hierarchical Decl tree (containers kept in `Decl::container`).
pub fn flatten(decls: &[Decl], out: &mut Vec<Decl>) {
    for d in decls {
        out.push(d.clone());
        flatten(&d.children, out);
    }
}

#[allow(deprecated)]
fn to_document_symbol(decl: &Decl) -> DocumentSymbol {
    DocumentSymbol {
        name: decl.name.clone(),
        detail: None,
        kind: decl.kind,
        tags: None,
        deprecated: None,
        range: decl.range,
        selection_range: decl.selection_range,
        children: {
            let kids: Vec<&Decl> = decl
                .children
                .iter()
                .filter(|d| d.node_kind != "declArg")
                .collect();
            if kids.is_empty() {
                None
            } else {
                Some(kids.into_iter().map(to_document_symbol).collect())
            }
        },
    }
}

pub fn document_symbols(text: &str, tree: &Tree, opts: &SymbolOptions) -> Vec<DocumentSymbol> {
    let mut decls = extract(text, tree);
    apply_options(&mut decls, opts);
    decls.iter().map(to_document_symbol).collect()
}

#[allow(deprecated)]
fn flatten_info(uri: &Uri, decls: &[Decl], out: &mut Vec<SymbolInformation>) {
    for decl in decls {
        if decl.node_kind == "declArg" {
            continue;
        }
        out.push(SymbolInformation {
            name: decl.name.clone(),
            kind: decl.kind,
            tags: None,
            deprecated: None,
            location: Location {
                uri: uri.clone(),
                range: decl.range,
            },
            container_name: decl.container.clone(),
        });
        flatten_info(uri, &decl.children, out);
    }
}

pub fn flat_symbols(
    uri: &Uri,
    text: &str,
    tree: &Tree,
    opts: &SymbolOptions,
) -> Vec<SymbolInformation> {
    let mut decls = extract(text, tree);
    apply_options(&mut decls, opts);
    let mut out = Vec::new();
    flatten_info(uri, &decls, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "unit Demo;\ninterface\ntype\n  TThing = class\n    procedure DoIt;\n  end;\nvar\n  G: integer;\nimplementation\nprocedure TThing.DoIt;\nbegin\nend;\nend.\n";

    #[test]
    fn extract_tracks_sections_and_dotted_impl_names() {
        let (tree, _) = crate::pascal::parse::parse(SRC);
        let mut flat = Vec::new();
        flatten(&extract(SRC, &tree), &mut flat);
        let names: Vec<(&str, Section)> =
            flat.iter().map(|d| (d.name.as_str(), d.section)).collect();
        assert!(names.contains(&("TThing", Section::Interface)));
        assert!(names.contains(&("DoIt", Section::Interface)));
        assert!(names.contains(&("G", Section::Interface)));
        assert!(names.contains(&("TThing.DoIt", Section::Implementation)));
    }

    #[test]
    fn suffix_policy_appends_dollar_n() {
        let src = "unit O;\ninterface\nprocedure Foo(a: integer);\nprocedure Foo(a: string);\nimplementation\nend.\n";
        let (tree, _) = crate::pascal::parse::parse(src);
        let opts = SymbolOptions {
            exclude_symbols: Vec::new(),
            overload_policy: "Suffix".to_string(),
        };
        let syms = document_symbols(src, &tree, &opts);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Foo", "Foo$1"]);
    }

    #[test]
    fn ignore_policy_drops_extras() {
        let src = "unit O;\ninterface\nprocedure Foo(a: integer);\nprocedure Foo(a: string);\nimplementation\nend.\n";
        let (tree, _) = crate::pascal::parse::parse(src);
        let opts = SymbolOptions {
            exclude_symbols: Vec::new(),
            overload_policy: "Ignore".to_string(),
        };
        let syms = document_symbols(src, &tree, &opts);
        assert_eq!(syms.len(), 1);
    }

    #[test]
    fn exclude_symbols_filters_fields_and_constants() {
        let src = "unit E;\ninterface\ntype\n  TRec = record\n    FVal: integer;\n  end;\nconst\n  MaxN = 10;\nimplementation\nend.\n";
        let (tree, _) = crate::pascal::parse::parse(src);
        let opts = SymbolOptions {
            exclude_symbols: vec!["fields".to_string(), "constants".to_string()],
            overload_policy: "Suffix".to_string(),
        };
        let syms = document_symbols(src, &tree, &opts);
        let mut flat = Vec::new();
        for s in &syms {
            flat.push(s.name.clone());
            if let Some(ch) = &s.children {
                flat.extend(ch.iter().map(|c| c.name.clone()));
            }
        }
        assert!(flat.contains(&"TRec".to_string()));
        assert!(!flat.contains(&"FVal".to_string()));
        assert!(!flat.contains(&"MaxN".to_string()));
    }

    #[test]
    fn selection_range_is_the_identifier() {
        let src = "unit S;\ninterface\ntype\n  TThing = class\n  end;\nimplementation\nend.\n";
        let (tree, _) = crate::pascal::parse::parse(src);
        let opts = SymbolOptions::default();
        let syms = document_symbols(src, &tree, &opts);
        let t = syms.iter().find(|s| s.name == "TThing").unwrap();
        assert_eq!(t.selection_range.start.line, 3);
        assert_eq!(t.selection_range.start.character, 2);
        assert_eq!(t.selection_range.end.character, 8);
        assert!(t.range.end.line > t.selection_range.end.line);
    }
}
