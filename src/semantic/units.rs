//! Unit cache: load/parse units on demand, resolve the uses clause against
//! the search paths and `{$I ...}` includes against the include paths
//! (PLAN.md §5).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::Tree;

use crate::pascal::parse::{self, ParseError};

/// Extensions searched when resolving a unit name (case-insensitive).
pub const UNIT_EXTENSIONS: [&str; 7] = ["pas", "pp", "p", "inc", "lpr", "dpr", "dpk"];

pub struct UnitCache {
    /// Directories searched for `uses` units (`-Fu`, workspace folders, ...).
    pub search_paths: Vec<PathBuf>,
    /// Directories searched for `{$I file}` includes (`-Fi`/`-I`, ...).
    pub include_paths: Vec<PathBuf>,
    /// Parsed units keyed by canonical file path.
    cache: HashMap<PathBuf, (Tree, Vec<ParseError>)>,
    /// Source texts of the cached units (for uses-of-uses recursion).
    texts: HashMap<PathBuf, String>,
    /// Memoized unit name -> path resolution (None = not found).
    resolved: HashMap<String, Option<PathBuf>>,
}

impl UnitCache {
    pub fn new(search_paths: Vec<PathBuf>) -> Self {
        Self {
            search_paths,
            include_paths: Vec::new(),
            cache: HashMap::new(),
            texts: HashMap::new(),
            resolved: HashMap::new(),
        }
    }

    pub fn set_include_paths(&mut self, include_paths: Vec<PathBuf>) {
        self.include_paths = include_paths;
    }

    /// Resolve a unit name to a file path via the search paths, trying
    /// `<name>.{pas,pp,p,inc,lpr,dpr,dpk}` case-insensitively; dotted names
    /// (`A.B`) also try the nested `a/b.{ext}` layout.
    pub fn resolve(&mut self, unit_name: &str) -> Option<PathBuf> {
        let key = unit_name.to_lowercase();
        if let Some(cached) = self.resolved.get(&key) {
            return cached.clone();
        }
        let found = self.find_unit(unit_name);
        self.resolved.insert(key, found.clone());
        found
    }

    fn find_unit(&self, unit_name: &str) -> Option<PathBuf> {
        let candidates = unit_file_candidates(unit_name);
        for dir in &self.search_paths {
            // Scan the directory first so the real on-disk casing is
            // returned even on case-insensitive filesystems.
            for cand in &candidates {
                if let Some(path) = resolve_case_insensitive(dir, cand)
                    && path.is_file()
                {
                    return Some(path);
                }
                let direct = dir.join(cand);
                if direct.is_file() {
                    return Some(direct);
                }
            }
        }
        None
    }

    /// Resolve a unit name and load+parse it. Returns the file path.
    pub fn load_unit(&mut self, unit_name: &str) -> Option<PathBuf> {
        let path = self.resolve(unit_name)?;
        self.load(&path)?;
        Some(path)
    }

    /// Load and parse a file on demand, cached by path.
    pub fn load(&mut self, path: &Path) -> Option<&(Tree, Vec<ParseError>)> {
        if !self.cache.contains_key(path) {
            let text = std::fs::read_to_string(path).ok()?;
            let parsed = parse::parse(&text);
            self.texts.insert(path.to_path_buf(), text);
            self.cache.insert(path.to_path_buf(), parsed);
        }
        self.cache.get(path)
    }

    /// Source text of a previously loaded file.
    pub fn text(&self, path: &Path) -> Option<&str> {
        self.texts.get(path).map(String::as_str)
    }

    /// Unit names of the interface and implementation `uses` clauses of the
    /// given tree.
    pub fn uses_of(tree: &Tree, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        collect_uses(tree.root_node(), text, &mut out);
        out
    }

    /// Transitive closure of the uses clause: resolve each used unit via the
    /// search paths and recurse into its own uses clause.
    pub fn resolve_uses(&mut self, tree: &Tree, text: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        self.collect_uses(tree, text, &mut out, &mut seen);
        out
    }

    fn collect_uses(
        &mut self,
        tree: &Tree,
        text: &str,
        out: &mut Vec<PathBuf>,
        seen: &mut HashSet<PathBuf>,
    ) {
        for name in Self::uses_of(tree, text) {
            let Some(path) = self.resolve(&name) else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            out.push(path.clone());
            if self.load(&path).is_some() {
                let (unit_tree, _) = self.cache[&path].clone();
                let Some(unit_text) = self.texts.get(&path).cloned() else {
                    continue;
                };
                self.collect_uses(&unit_tree, &unit_text, out, seen);
            }
        }
    }

    /// Filenames referenced by `{$I file}` / `{$INCLUDE file}` directives.
    pub fn includes_of(tree: &Tree, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        collect_includes(tree.root_node(), text, &mut out);
        out
    }

    /// Resolve an include filename via the include paths (then the search
    /// paths), case-insensitive; a bare name also tries `<name>.inc`.
    pub fn resolve_include(&self, filename: &str) -> Option<PathBuf> {
        let wanted = filename
            .trim()
            .trim_matches(|c| c == '\'' || c == '"')
            .to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let mut candidates = vec![wanted.clone()];
        if !wanted.contains('.') {
            candidates.push(format!("{wanted}.inc"));
        }
        for dir in self.include_paths.iter().chain(self.search_paths.iter()) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if candidates.contains(&fname.to_lowercase()) {
                        return Some(path);
                    }
                }
            }
            for cand in &candidates {
                let direct = dir.join(cand);
                if direct.is_file() {
                    return Some(direct);
                }
            }
        }
        None
    }
}

/// Candidate relative file paths for a unit name: `<name>.{ext}` for every
/// unit extension plus, for dotted (Delphi namespace) names like `A.B`, the
/// nested segments `a/b.{ext}` — the flat `a.b.pas` file is tried first, then
/// the nested `a/b.pas` layout.
fn unit_file_candidates(unit_name: &str) -> Vec<PathBuf> {
    let wanted = unit_name.to_lowercase();
    let mut out: Vec<PathBuf> = Vec::new();
    for ext in UNIT_EXTENSIONS {
        out.push(PathBuf::from(format!("{wanted}.{ext}")));
    }
    if wanted.contains('.') {
        for ext in UNIT_EXTENSIONS {
            let mut nested = PathBuf::new();
            for seg in wanted.split('.') {
                nested.push(seg);
            }
            nested.set_extension(ext);
            out.push(nested);
        }
    }
    out
}

/// Resolve `rel` under `base`, matching each path segment against the on-disk
/// entries case-insensitively so the real casing is returned even on
/// case-insensitive filesystems.
fn resolve_case_insensitive(base: &Path, rel: &Path) -> Option<PathBuf> {
    let mut cur = base.to_path_buf();
    for comp in rel.components() {
        let name = comp.as_os_str().to_str()?;
        let mut next = None;
        if let Ok(entries) = std::fs::read_dir(&cur) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(name)
                {
                    next = Some(entry.path());
                    break;
                }
            }
        }
        cur = next?;
    }
    Some(cur)
}

fn collect_uses(node: tree_sitter::Node, text: &str, out: &mut Vec<String>) {
    if node.kind() == "declUses" {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "moduleName" {
                // Take the leading run of identifiers (dotted unit names);
                // a broken `in 'path'` tail is ignored.
                let mut parts: Vec<String> = Vec::new();
                let mut mcursor = child.walk();
                for part in child.children(&mut mcursor) {
                    if part.kind() == "identifier" {
                        parts.push(node_text(part, text).to_string());
                    } else {
                        break;
                    }
                }
                if !parts.is_empty() {
                    out.push(parts.join("."));
                }
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_uses(child, text, out);
    }
}

fn collect_includes(node: tree_sitter::Node, text: &str, out: &mut Vec<String>) {
    if node.kind() == "pp"
        && let Some(name) = parse_include_directive(node_text(node, text))
    {
        out.push(name);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_includes(child, text, out);
    }
}

/// Parse `{$I file.inc}` / `{$INCLUDE 'file.inc'}`; returns None for state
/// switches like `{$I+}`.
fn parse_include_directive(directive: &str) -> Option<String> {
    let inner = directive
        .trim()
        .strip_prefix("{$")?
        .strip_suffix('}')?
        .trim();
    let mut tokens = inner.split_whitespace();
    let keyword = tokens.next()?;
    if !keyword.eq_ignore_ascii_case("I") && !keyword.eq_ignore_ascii_case("INCLUDE") {
        return None;
    }
    let rest = tokens.collect::<Vec<_>>().join(" ");
    let name = rest.trim_matches(|c| c == '\'' || c == '"').trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn node_text<'a>(node: tree_sitter::Node, text: &'a str) -> &'a str {
    &text[node.byte_range()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_of_collects_interface_and_implementation() {
        let src = "unit U;\ninterface\nuses SysUtils, Classes;\nimplementation\nuses Math;\nend.\n";
        let (tree, _) = parse::parse(src);
        assert_eq!(
            UnitCache::uses_of(&tree, src),
            vec!["SysUtils", "Classes", "Math"]
        );
    }

    #[test]
    fn includes_of_parses_i_directive() {
        let src = "unit U;\n{$I inc1.inc}\n{$INCLUDE 'inc2.inc'}\n{$I+}\ninterface\nend.\n";
        let (tree, _) = parse::parse(src);
        assert_eq!(
            UnitCache::includes_of(&tree, src),
            vec!["inc1.inc", "inc2.inc"]
        );
    }

    #[test]
    fn resolve_is_case_insensitive() {
        let dir = std::env::temp_dir().join(format!("pascaloxide-units-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("MyUnit.PAS"),
            "unit MyUnit; interface implementation end.\n",
        )
        .unwrap();
        let mut cache = UnitCache::new(vec![dir.clone()]);
        assert_eq!(cache.resolve("myunit"), Some(dir.join("MyUnit.PAS")));
        assert_eq!(cache.resolve("MYUNIT"), Some(dir.join("MyUnit.PAS")));
        assert_eq!(cache.resolve("nope"), None);
        let path = cache.load_unit("myunit").unwrap();
        assert!(cache.load(&path).is_some());
        assert!(cache.text(&path).unwrap().contains("unit MyUnit"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolve_uses_is_transitive() {
        let dir = std::env::temp_dir().join(format!("pascaloxide-uses-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("b.pas"),
            "unit B; interface uses C; implementation end.\n",
        )
        .unwrap();
        std::fs::write(dir.join("c.pas"), "unit C; interface implementation end.\n").unwrap();
        let src = "unit A; interface uses B; implementation end.\n";
        let (tree, _) = parse::parse(src);
        let mut cache = UnitCache::new(vec![dir.clone()]);
        let uses = cache.resolve_uses(&tree, src);
        assert_eq!(uses, vec![dir.join("b.pas"), dir.join("c.pas")]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolve_include_via_include_paths() {
        let dir = std::env::temp_dir().join(format!("pascaloxide-inc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Defs.INC"), "// defs\n").unwrap();
        let mut cache = UnitCache::new(Vec::new());
        cache.set_include_paths(vec![dir.clone()]);
        assert_eq!(
            cache.resolve_include("defs.inc"),
            Some(dir.join("Defs.INC"))
        );
        assert_eq!(cache.resolve_include("defs"), Some(dir.join("Defs.INC")));
        assert_eq!(cache.resolve_include("missing"), None);
        std::fs::remove_dir_all(&dir).ok();
    }
}
