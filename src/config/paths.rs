//! Workspace path collection (PLAN.md §3): workspace folders minus
//! excludeWorkspaceFolders, plus -Fu/-Fi from fpcOptions via the regex
//! `^(-(Fu|Fi)+)(.*)$` (hand-rolled below; quoted if spaced); ignore dirs
//! `.git`, dot-dirs, `backup`, `lib`, `*.dsym*`, `*.app*`.

use std::path::PathBuf;

use lsp_types::Uri;

use crate::server::context::ServerContext;
use crate::server::settings::ServerSettings;

/// Workspace folders plus the -Fu/-Fi paths extracted from `fpcOptions`.
#[derive(Debug, Clone)]
pub struct WorkspacePaths {
    /// Effective workspace folders (excludes applied).
    pub folders: Vec<Uri>,
    /// -Fu paths, plus the folders when
    /// `include_workspace_folders_as_unit_paths` is set.
    pub unit_paths: Vec<PathBuf>,
    /// -Fi/-I paths, plus the folders when
    /// `include_workspace_folders_as_include_paths` is set.
    pub include_paths: Vec<PathBuf>,
}

/// -Fu/-Fi extraction from fpcOptions entries, hand-rolled equivalent of the
/// regex `^(-(Fu|Fi)+)(.*)$`: strip the leading `-Fu`/`-Fi`/`-I` run, the rest
/// is the path (quotes stripped when the path is spaced). Returns
/// (unit_paths, include_paths); `-Fu` marks unit paths, `-Fi`/`-I` include
/// paths, and combined runs like `-FuFi` feed both.
pub fn fpc_option_paths(fpc_options: &[String]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut unit_paths = Vec::new();
    let mut include_paths = Vec::new();
    for opt in fpc_options {
        // Regex `^(-(Fu|Fi)+)(.*)$`: strip the leading `-`, then the run of
        // Fu/Fi (plus FPC's `-I` include switch); the rest is the path.
        let Some(mut rest) = strip_flag(opt, "-") else {
            continue;
        };
        let mut is_unit = false;
        let mut is_include = false;
        loop {
            if let Some(r) = strip_flag(rest, "Fu") {
                rest = r;
                is_unit = true;
            } else if let Some(r) = strip_flag(rest, "Fi") {
                rest = r;
                is_include = true;
            } else if let Some(r) = strip_flag(rest, "I") {
                rest = r;
                is_include = true;
            } else {
                break;
            }
        }
        if !is_unit && !is_include {
            continue;
        }
        let path = rest.trim().trim_matches('"').trim_matches('\'');
        if path.is_empty() {
            continue;
        }
        let path = PathBuf::from(path);
        if is_unit {
            unit_paths.push(path.clone());
        }
        if is_include {
            include_paths.push(path);
        }
    }
    (unit_paths, include_paths)
}

/// Case-insensitive prefix strip for ASCII flags.
fn strip_flag<'a>(s: &'a str, flag: &str) -> Option<&'a str> {
    let prefix = s.get(..flag.len())?;
    if prefix.eq_ignore_ascii_case(flag) {
        Some(&s[flag.len()..])
    } else {
        None
    }
}

/// Workspace paths for a live server context.
pub fn workspace_paths(ctx: &ServerContext) -> WorkspacePaths {
    workspace_paths_from(&ctx.settings, &ctx.effective_workspace_folders())
}

/// Workspace paths from explicit settings + folders (used by `discover`, which
/// has no context). Folders are the already-filtered effective ones.
pub fn workspace_paths_from(settings: &ServerSettings, folders: &[Uri]) -> WorkspacePaths {
    let (mut unit_paths, mut include_paths) = fpc_option_paths(&settings.fpc_options);
    for folder in folders {
        let path = PathBuf::from(folder.path().as_str());
        if settings.include_workspace_folders_as_unit_paths {
            unit_paths.push(path.clone());
        }
        if settings.include_workspace_folders_as_include_paths {
            include_paths.push(path);
        }
    }
    WorkspacePaths {
        folders: folders.to_vec(),
        unit_paths,
        include_paths,
    }
}

/// Workspace folders minus `excludeWorkspaceFolders` entries (substring
/// match on the path, PLAN.md §3).
pub fn effective_folders(settings: &ServerSettings, folders: &[Uri]) -> Vec<Uri> {
    folders
        .iter()
        .filter(|f| {
            !settings
                .exclude_workspace_folders
                .iter()
                .any(|ex| !ex.is_empty() && f.path().as_str().contains(ex.as_str()))
        })
        .cloned()
        .collect()
}

pub fn is_ignored_dir(name: &str) -> bool {
    name.starts_with('.')
        || name == "backup"
        || name == "lib"
        || name.contains(".dsym")
        || name.contains(".app")
}
