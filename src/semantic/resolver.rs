//! Resolver operations (CodeToolBoss equivalents, PLAN.md §5):
//! FindMainDeclaration (definition), FindDeclaration (declaration),
//! JumpToMethod (implementation), identifier/references helpers, and the
//! identifier gathering used by completion.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lsp_types::{Location, Position, Range, SymbolKind, Uri};
use tree_sitter::{Node, Point, Tree};

use crate::config::paths::is_ignored_dir;
use crate::semantic::symbols::{self, Section};
use crate::semantic::units::UnitCache;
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

/// A parsed source file taking part in cross-file resolution.
pub struct SourceFile {
    pub uri: Uri,
    pub text: String,
    pub tree: Tree,
}

/// A declaration hit in some scanned source file.
#[derive(Debug, Clone)]
pub struct DeclHit {
    pub name: String,
    pub uri: Uri,
    pub range: Range,
    pub selection_range: Range,
    pub kind: SymbolKind,
    pub section: Section,
    pub is_forward: bool,
}

pub fn uri_for_path(path: &Path) -> Option<Uri> {
    format!("file://{}", path.display()).parse().ok()
}

/// Hardcoded project-source extensions for the recursive workspace glob
/// (PLAN.md §5: NOT scanFilePatterns).
fn is_project_source(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let e = e.to_lowercase();
            e == "pas" || e == "pp" || e == "p"
        })
        .unwrap_or(false)
}

/// Cap on unit files pulled in through the search paths (FPCDIR rtl,
/// LAZARUSDIR lcl/components, -Fu) per scan, to bound LCL-sized closures.
const MAX_SEARCH_PATH_SOURCES: usize = 200;

fn push_disk_source(path: &Path, out: &mut Vec<SourceFile>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let (tree, _) = crate::pascal::parse::parse(&text);
    let Some(uri) = uri_for_path(path) else {
        return;
    };
    out.push(SourceFile { uri, text, tree });
}

fn glob_sources(dir: &Path, seen: &mut HashSet<PathBuf>, out: &mut Vec<SourceFile>) {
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
            glob_sources(&path, seen, out);
        } else if is_project_source(&path) && seen.insert(path.clone()) {
            push_disk_source(&path, out);
        }
    }
}

/// Scan order (PLAN.md §5): open documents first (the current document, then
/// the rest sorted by path), then `config.project_files`, then a recursive
/// glob of the effective workspace folders for `*.pas`/`*.pp`/`*.p`,
/// skipping ignored dirs. Finally, the units resolved through the UnitCache
/// search paths (FPCDIR rtl, LAZARUSDIR lcl/components, -Fu): the uses
/// clauses of the current document and of each project file are resolved
/// transitively and every resolved unit file is appended (deduped by path,
/// capped at [`MAX_SEARCH_PATH_SOURCES`]) so RTL/LCL units living outside the
/// workspace take part in definition/references/hover.
pub fn scan_sources(ctx: &ServerContext, current: &Uri) -> Vec<SourceFile> {
    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    if let Some(doc) = ctx.documents.get(current)
        && let Some(tree) = &doc.tree
    {
        seen.insert(PathBuf::from(current.path().as_str()));
        out.push(SourceFile {
            uri: current.clone(),
            text: doc.text.clone(),
            tree: tree.clone(),
        });
    }
    let mut others: Vec<&Uri> = ctx.documents.keys().filter(|u| *u != current).collect();
    others.sort_by_key(|u| u.path().as_str().to_string());
    for uri in others {
        if let Some(doc) = ctx.documents.get(uri)
            && let Some(tree) = &doc.tree
        {
            seen.insert(PathBuf::from(uri.path().as_str()));
            out.push(SourceFile {
                uri: uri.clone(),
                text: doc.text.clone(),
                tree: tree.clone(),
            });
        }
    }
    for path in &ctx.config.project_files {
        if seen.insert(path.clone()) {
            push_disk_source(path, &mut out);
        }
    }
    for folder in ctx.effective_workspace_folders() {
        glob_sources(Path::new(folder.path().as_str()), &mut seen, &mut out);
    }
    // Search-path units (RTL/LCL/-Fu) invisible to the workspace glob: build
    // the UnitCache from the resolved config, take the transitive uses
    // closure of the current document and of each project file, and push
    // every resolved unit file as a SourceFile (dedupe by path, cap the
    // total to bound LCL scans).
    let mut cache = unit_cache(ctx);
    let mut roots: Vec<(Tree, String)> = Vec::new();
    if let Some(doc) = ctx.documents.get(current)
        && let Some(tree) = &doc.tree
    {
        roots.push((tree.clone(), doc.text.clone()));
    }
    for path in &ctx.config.project_files {
        if let Ok(text) = std::fs::read_to_string(path) {
            let (tree, _) = crate::pascal::parse::parse(&text);
            roots.push((tree, text));
        }
    }
    let mut search_path_sources = 0usize;
    for (tree, text) in &roots {
        for unit_path in cache.resolve_uses(tree, text) {
            if search_path_sources >= MAX_SEARCH_PATH_SOURCES {
                break;
            }
            if seen.insert(unit_path.clone()) {
                push_disk_source(&unit_path, &mut out);
                search_path_sources += 1;
            }
        }
    }
    out
}

fn hits_in(src: &SourceFile) -> Vec<DeclHit> {
    let mut flat = Vec::new();
    symbols::flatten(&symbols::extract(&src.text, &src.tree), &mut flat);
    flat.into_iter()
        .map(|d| DeclHit {
            name: d.name,
            uri: src.uri.clone(),
            range: d.range,
            selection_range: d.selection_range,
            kind: d.kind,
            section: d.section,
            is_forward: d.is_forward,
        })
        .collect()
}

fn name_matches(decl_name: &str, name: &str, allow_dotted_tail: bool) -> bool {
    if decl_name.eq_ignore_ascii_case(name) {
        return true;
    }
    if allow_dotted_tail
        && decl_name.contains('.')
        && let Some(last) = decl_name.rsplit('.').next()
    {
        return last.eq_ignore_ascii_case(name);
    }
    false
}

/// FindMainDeclaration (definition): the interface or forward declaration.
pub fn find_main_declaration(ctx: &ServerContext, uri: &Uri, name: &str) -> Option<Location> {
    let mut fallback = None;
    for src in scan_sources(ctx, uri) {
        for hit in hits_in(&src) {
            if name_matches(&hit.name, name, false) {
                let loc = Location {
                    uri: hit.uri.clone(),
                    range: hit.range,
                };
                if hit.section == Section::Interface || hit.is_forward {
                    return Some(loc);
                }
                if fallback.is_none() {
                    fallback = Some(loc);
                }
            }
        }
    }
    fallback
}

/// FindDeclaration (declaration): the first declaration in scan order.
pub fn find_declaration(ctx: &ServerContext, uri: &Uri, name: &str) -> Option<Location> {
    find_declaration_hit(ctx, uri, name).map(|hit| Location {
        uri: hit.uri,
        range: hit.range,
    })
}

/// FindDeclaration with full hit info (used by hover for doc comments).
pub fn find_declaration_hit(ctx: &ServerContext, uri: &Uri, name: &str) -> Option<DeclHit> {
    for src in scan_sources(ctx, uri) {
        for hit in hits_in(&src) {
            if name_matches(&hit.name, name, true) {
                return Some(hit);
            }
        }
    }
    None
}

/// JumpToMethod (implementation): a dotted `Type.Method` declaration in the
/// implementation section.
pub fn jump_to_method(ctx: &ServerContext, uri: &Uri, name: &str) -> Option<Location> {
    for src in scan_sources(ctx, uri) {
        for hit in hits_in(&src) {
            if hit.section == Section::Implementation
                && hit.name.contains('.')
                && name_matches(&hit.name, name, true)
            {
                return Some(Location {
                    uri: hit.uri.clone(),
                    range: hit.range,
                });
            }
        }
    }
    None
}

/// Text of a file taking part in resolution: in-memory for open documents,
/// from disk otherwise.
pub fn source_text(ctx: &ServerContext, uri: &Uri) -> Option<String> {
    if let Some(doc) = ctx.documents.get(uri) {
        return Some(doc.text.clone());
    }
    std::fs::read_to_string(uri.path().as_str()).ok()
}

/// A UnitCache built from the resolved config plus the workspace folders
/// (gated by includeWorkspaceFoldersAsUnitPaths/IncludePaths).
pub fn unit_cache(ctx: &ServerContext) -> UnitCache {
    let mut search_paths = ctx.config.unit_paths.clone();
    let mut include_paths = ctx.config.include_paths.clone();
    if ctx.settings.include_workspace_folders_as_unit_paths {
        for f in ctx.effective_workspace_folders() {
            search_paths.push(PathBuf::from(f.path().as_str()));
        }
    }
    if ctx.settings.include_workspace_folders_as_include_paths {
        for f in ctx.effective_workspace_folders() {
            include_paths.push(PathBuf::from(f.path().as_str()));
        }
    }
    let mut cache = UnitCache::new(search_paths);
    cache.set_include_paths(include_paths);
    cache
}

/// All declarations of a source as (display name, real SymbolKind) pairs,
/// dotted implementation names reduced to their method segment.
pub fn collect_identifiers(text: &str, tree: &Tree) -> Vec<(String, SymbolKind)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut flat = Vec::new();
    symbols::flatten(&symbols::extract(text, tree), &mut flat);
    for d in flat {
        let label = d.name.rsplit('.').next().unwrap_or(&d.name).to_string();
        if seen.insert(label.to_lowercase()) {
            out.push((label, d.kind));
        }
    }
    out
}

/// One completion candidate gathered from the current document and the
/// units it directly uses (via the UnitCache).
#[derive(Debug, Clone)]
pub struct Ident {
    pub label: String,
    pub detail: String,
    pub kind: SymbolKind,
    pub is_unit: bool,
    pub type_name: Option<String>,
}

fn split_name(name: &str, container: Option<&str>) -> (String, Option<String>) {
    if let Some((head, tail)) = name.split_once('.') {
        (tail.to_string(), Some(head.to_string()))
    } else {
        (name.to_string(), container.map(str::to_string))
    }
}

/// Completion `detail`: the declared type when known (name is the label);
/// enum members keep their enum, units keep "Unit <name>". The source file
/// is intentionally NOT here — it belongs to the hover/docs hint only.
fn detail_of(
    label: &str,
    container: Option<&str>,
    kind: SymbolKind,
    type_name: Option<&str>,
) -> String {
    if kind == SymbolKind::ENUM_MEMBER {
        format!("Enum ({})", container.unwrap_or(""))
    } else if let Some(t) = type_name {
        t.to_string()
    } else if let Some(c) = container {
        format!("{c}.{label}")
    } else {
        label.to_string()
    }
}

/// Gather identifiers from the current document plus its directly used
/// units (bounded: current doc + direct uses, no transitive walk).
pub fn gather_idents(ctx: &ServerContext, uri: &Uri) -> Vec<Ident> {
    let mut out = Vec::new();
    let Some(doc) = ctx.documents.get(uri) else {
        return out;
    };
    let Some(tree) = &doc.tree else {
        return out;
    };
    let mut flat = Vec::new();
    symbols::flatten(&symbols::extract(&doc.text, tree), &mut flat);
    for d in &flat {
        let (label, container) = split_name(&d.name, d.container.as_deref());
        out.push(Ident {
            detail: detail_of(&label, container.as_deref(), d.kind, d.type_name.as_deref()),
            label,
            kind: d.kind,
            is_unit: false,
            type_name: d.type_name.clone(),
        });
    }
    let mut cache = unit_cache(ctx);
    for unit_name in UnitCache::uses_of(tree, &doc.text) {
        out.push(Ident {
            detail: format!("Unit {unit_name}"),
            label: unit_name.clone(),
            kind: SymbolKind::MODULE,
            is_unit: true,
            type_name: None,
        });
        let Some(path) = cache.load_unit(&unit_name) else {
            continue;
        };
        let Some((unit_tree, _)) = cache.load(&path).cloned() else {
            continue;
        };
        let Some(unit_text) = cache.text(&path).map(str::to_string) else {
            continue;
        };
        let mut uflat = Vec::new();
        symbols::flatten(&symbols::extract(&unit_text, &unit_tree), &mut uflat);
        for d in &uflat {
            let (label, container) = split_name(&d.name, d.container.as_deref());
            out.push(Ident {
                detail: detail_of(&label, container.as_deref(), d.kind, d.type_name.as_deref()),
                label,
                kind: d.kind,
                is_unit: false,
                type_name: d.type_name.clone(),
            });
        }
    }
    out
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

/// Inverse of `offset_to_position` (0-based LSP position -> byte offset).
pub fn position_to_offset(text: &str, position: Position) -> usize {
    let mut offset = 0usize;
    for (idx, line) in text.split_inclusive('\n').enumerate() {
        if idx as u32 == position.line {
            for (col, (i, c)) in line.char_indices().enumerate() {
                if col as u32 == position.character {
                    return offset + i;
                }
                if c == '\n' {
                    break;
                }
            }
            return offset + line.len();
        }
        offset += line.len();
    }
    text.len()
}
