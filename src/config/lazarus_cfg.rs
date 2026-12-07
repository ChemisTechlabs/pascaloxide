//! Lazarus XML guessing (PasLS.LazConfig.pas): probe XDG config dir, ~/.lazarus,
//! XDG global for environmentoptions.xml (LazarusDirectory, FPCSourceDirectory,
//! CompilerFilename) and fpcdefines.xml (RealCompiler OS/CPU attrs).

use std::path::{Path, PathBuf};

use crate::config::env::{self, env_var};
use crate::config::xml;

#[derive(Debug, Clone, Default)]
pub struct LazarusConfig {
    pub lazarus_dir: Option<PathBuf>,
    pub fpc_source_dir: Option<PathBuf>,
    pub compiler: Option<String>,
    pub target_os: Option<String>,
    pub target_cpu: Option<String>,
}

/// Probe the well-known Lazarus config directories, in order:
/// `$XDG_CONFIG_HOME/lazarus`, `~/.config/lazarus`, `~/.lazarus`, then each
/// `XDG_CONFIG_DIRS` entry (default `/etc/xdg`) + `/lazarus`.
pub fn guess() -> Option<LazarusConfig> {
    for dir in probe_dirs() {
        if let Some(cfg) = guess_from(&dir) {
            return Some(cfg);
        }
    }
    None
}

/// Guess from a single config directory: reads `environmentoptions.xml` and
/// `fpcdefines.xml` when present. Returns None when neither file exists.
pub fn guess_from(dir: &Path) -> Option<LazarusConfig> {
    let env_xml = std::fs::read_to_string(dir.join("environmentoptions.xml")).ok();
    let defines_xml = std::fs::read_to_string(dir.join("fpcdefines.xml")).ok();
    if env_xml.is_none() && defines_xml.is_none() {
        return None;
    }
    let mut cfg = LazarusConfig::default();
    if let Some(text) = env_xml {
        cfg.lazarus_dir = xml::element_attr(&text, "LazarusDirectory", "Value").map(PathBuf::from);
        cfg.fpc_source_dir =
            xml::element_attr(&text, "FPCSourceDirectory", "Value").map(PathBuf::from);
        cfg.compiler = xml::element_attr(&text, "CompilerFilename", "Value");
    }
    if let Some(text) = defines_xml
        && let Some(tag) = xml::find_element_tag(&text, "RealCompiler")
    {
        let attrs = xml::parse_attrs(tag);
        cfg.target_os = xml::attr(&attrs, "OS").map(|v| v.to_string());
        cfg.target_cpu = xml::attr(&attrs, "CPU").map(|v| v.to_string());
    }
    Some(cfg)
}

fn probe_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(xdg) = env_var("XDG_CONFIG_HOME") {
        dirs.push(PathBuf::from(xdg).join("lazarus"));
    }
    if let Some(home) = home_dir() {
        dirs.push(home.join(".config").join("lazarus"));
        dirs.push(home.join(".lazarus"));
    }
    match env_var("XDG_CONFIG_DIRS") {
        Some(list) => {
            for dir in list.split(':').filter(|s| !s.is_empty()) {
                dirs.push(PathBuf::from(dir).join("lazarus"));
            }
        }
        None => dirs.push(PathBuf::from("/etc/xdg").join("lazarus")),
    }
    dirs
}

fn home_dir() -> Option<PathBuf> {
    env_var("HOME")
        .or_else(|| env_var("USERPROFILE"))
        .map(PathBuf::from)
}

/// Well-known LAZARUSDIR roots, probed (native only) when the LAZARUSDIR env
/// var and the XML guess yield nothing: `/usr/share/lazarus*`,
/// `/usr/local/share/lazarus*`, `/opt/lazarus*`, Homebrew shares, and
/// `~/lazarus*`.
pub fn well_known_lazarus_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for parent in [
        "/usr/share",
        "/usr/local/share",
        "/opt",
        "/usr/local",
        "/opt/homebrew/share",
        "/opt/homebrew",
    ] {
        push_prefixed(&mut roots, parent, "lazarus");
    }
    if let Some(home) = home_dir() {
        push_prefixed(&mut roots, &home.to_string_lossy(), "lazarus");
    }
    roots
}

/// Native-only fallback probe for LAZARUSDIR: the first well-known root (or
/// one of its immediate subdirectories) containing `lcl/` or `components/`.
#[cfg(not(target_family = "wasm"))]
pub fn probe_lazarus_dir() -> Option<PathBuf> {
    probe_lazarus_dir_from(&well_known_lazarus_roots())
}

/// First root in `roots` — or one of its immediate subdirectories — that
/// contains an `lcl/` or `components/` directory, the LAZARUSDIR layout
/// marker.
pub fn probe_lazarus_dir_from(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        for cand in env::with_subdirs(root) {
            if cand.join("lcl").is_dir() || cand.join("components").is_dir() {
                return Some(cand);
            }
        }
    }
    None
}

/// Push the subdirectories of `parent` whose name starts with `prefix`
/// (sorted), e.g. `/usr/share` + `lazarus` yields `/usr/share/lazarus`,
/// `/usr/share/lazarus-4.0`, ...
fn push_prefixed(roots: &mut Vec<PathBuf>, parent: &str, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    let mut subs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(prefix))
        })
        .collect();
    subs.sort();
    roots.extend(subs);
}
