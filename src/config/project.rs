//! .lpi/.lpk project parsing (PasLS.LazConfig.pas): CompilerOptions/SearchPaths
//! (OtherUnitFiles, IncludeFiles, SrcPath — semicolon-separated, `$(LazarusDir)`
//! macros expanded against the lazarus dir) + RequiredPackages/RequiredPkgs
//! (PackageName values) with BFS dependency repair over the packages' .lpk
//! files under the lazarus dir.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crate::config::paths::is_ignored_dir;
use crate::config::xml;

#[derive(Debug, Clone, Default)]
pub struct ProjectConfig {
    pub unit_paths: Vec<PathBuf>,
    pub include_paths: Vec<PathBuf>,
    pub required_packages: Vec<String>,
}

/// Parse a `.lpi`/`.lpk` project file. `lazarus_dir` expands `$(LazarusDir)`
/// macros in search paths; relative paths are resolved against the project
/// file's directory.
pub fn parse_project_file(path: &Path, lazarus_dir: Option<&Path>) -> Option<ProjectConfig> {
    let text = std::fs::read_to_string(path).ok()?;
    let project_dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut cfg = ProjectConfig::default();
    for element in ["OtherUnitFiles", "SrcPath"] {
        for value in xml::element_attrs_all(&text, element, "value") {
            push_search_paths(&mut cfg.unit_paths, &value, &project_dir, lazarus_dir);
        }
    }
    for value in xml::element_attrs_all(&text, "IncludeFiles", "value") {
        push_search_paths(&mut cfg.include_paths, &value, &project_dir, lazarus_dir);
    }
    for value in xml::element_attrs_all(&text, "PackageName", "value") {
        if !cfg
            .required_packages
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&value))
        {
            cfg.required_packages.push(value);
        }
    }
    Some(cfg)
}

/// BFS from the root project's required packages over their `.lpk` files under
/// `lazarus_dir` (dependency repair): each found package's own required
/// packages are enqueued. Returns the `.lpk` paths in BFS order; missing
/// packages are skipped.
pub fn bfs_required_packages(lazarus_dir: &Path, packages: &[String]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut queue: VecDeque<String> = packages.iter().cloned().collect();
    while let Some(pkg) = queue.pop_front() {
        let key = pkg.to_lowercase();
        if seen.iter().any(|s| s == &key) {
            continue;
        }
        seen.push(key);
        let Some(lpk) = find_package_lpk(lazarus_dir, &pkg) else {
            continue;
        };
        if let Some(cfg) = parse_project_file(&lpk, Some(lazarus_dir)) {
            for dep in cfg.required_packages {
                queue.push_back(dep);
            }
        }
        found.push(lpk);
    }
    found
}

/// Locate `<package>.lpk` under `lazarus_dir` (case-insensitive file name),
/// breadth-first over directories, skipping ignored dirs.
fn find_package_lpk(lazarus_dir: &Path, package: &str) -> Option<PathBuf> {
    let wanted = format!("{}.lpk", package.to_lowercase());
    let mut queue: VecDeque<PathBuf> = VecDeque::from([lazarus_dir.to_path_buf()]);
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if path.is_dir() {
                if !is_ignored_dir(&name) {
                    queue.push_back(path);
                }
            } else if name == wanted {
                return Some(path);
            }
        }
    }
    None
}

/// Split a semicolon-separated search-path value into paths, expanding
/// `$(LazarusDir)` macros and resolving relative entries against the project
/// directory.
fn push_search_paths(
    out: &mut Vec<PathBuf>,
    value: &str,
    project_dir: &Path,
    lazarus_dir: Option<&Path>,
) {
    for part in value.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let expanded = expand_lazarus_macros(part, lazarus_dir);
        let path = PathBuf::from(&expanded);
        let path = if path.is_absolute() {
            path
        } else {
            project_dir.join(path)
        };
        out.push(path);
    }
}

/// Expand `$(LazarusDir)` (any case) against `lazarus_dir`; without a lazarus
/// dir the text is returned unchanged.
pub fn expand_lazarus_macros(text: &str, lazarus_dir: Option<&Path>) -> String {
    let Some(dir) = lazarus_dir else {
        return text.to_string();
    };
    let needle = "$(lazarusdir)";
    let dir = dir.to_string_lossy().into_owned();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = find_ci(rest, needle) {
        out.push_str(&rest[..pos]);
        out.push_str(&dir);
        rest = &rest[pos + needle.len()..];
    }
    out.push_str(rest);
    out
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    if haystack.len() < needle.len() {
        return None;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}
