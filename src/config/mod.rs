//! Config discovery (PLAN.md §3): env fallback, ~/.lazarus XML guessing,
//! native-only well-known-root probing (FPCDIR/LAZARUSDIR layouts),
//! .lpi/.lpk project parsing, workspace path collection, platform defines.
//!
//! Discovery order at initialize (PasLS.General.pas:368-560): platform
//! defines -> env -> ~/.lazarus XML guess -> native-only fallback probing of
//! the well-known install roots -> ConfigureSingleProject from
//! `program` -> workspace paths (folders minus excludes + -Fu/-Fi from
//! fpcOptions) -> non-recursive workspace scan with scanFilePatterns.

pub mod env;
pub mod lazarus_cfg;
pub mod paths;
pub mod project;
pub mod xml;

use std::path::{Path, PathBuf};

use lsp_types::Uri;

use crate::server::settings::ServerSettings;
use lazarus_cfg::LazarusConfig;
use project::ProjectConfig;

/// Result of config discovery at initialize (PasLS.General.pas:368-560 order).
#[derive(Debug, Clone, Default)]
pub struct ResolvedConfig {
    /// Predefined symbols for the directive evaluator (platform defines,
    /// fpcdefines.xml, `-d`/`-u`/`-M` switches from fpcOptions).
    pub defines: Vec<String>,
    /// Unit search paths (-Fu, workspace folders, FPCDIR rtl, LAZARUSDIR, project).
    pub unit_paths: Vec<PathBuf>,
    /// Include search paths (-Fi/-I, workspace folders as include paths, project).
    pub include_paths: Vec<PathBuf>,
    /// Project files discovered from `program` / .lpi/.lpk + workspace scan.
    pub project_files: Vec<PathBuf>,
    /// Compiler filename from environmentoptions.xml / PP env.
    pub compiler: Option<String>,
    /// FPC source directory (FPCDIR / FPCSourceDirectory).
    pub fpc_source_dir: Option<PathBuf>,
    /// Lazarus directory (LAZARUSDIR / LazarusDirectory).
    pub lazarus_dir: Option<PathBuf>,
}

/// Ambient environment snapshot consumed by discovery. [`discover`] fills it
/// from the process env and the XML guess; tests (and the wasm entrypoint,
/// where nothing is probed) inject explicit values via [`discover_with`].
#[derive(Debug, Clone, Default)]
pub struct EnvSnapshot {
    pub compiler: Option<String>,
    pub fpc_source_dir: Option<PathBuf>,
    pub lazarus_dir: Option<PathBuf>,
    pub lazarus_cfg: Option<LazarusConfig>,
}

/// Run config discovery in the §3 order, probing the process environment, the
/// well-known Lazarus config directories, and — native only — the well-known
/// FPC/Lazarus install roots when env + XML yield nothing (e.g. a
/// Zed-spawned binary inherits neither FPCDIR/LAZARUSDIR nor ~/.lazarus).
pub fn discover(
    settings: &ServerSettings,
    root_uri: Option<&Uri>,
    workspace_folders: &[Uri],
) -> ResolvedConfig {
    let lazarus_cfg = lazarus_cfg::guess();
    #[cfg_attr(target_family = "wasm", allow(unused_mut))]
    let mut fpc_source_dir =
        env::fpc_dir().or_else(|| lazarus_cfg.as_ref().and_then(|c| c.fpc_source_dir.clone()));
    #[cfg_attr(target_family = "wasm", allow(unused_mut))]
    let mut lazarus_dir =
        env::lazarus_dir().or_else(|| lazarus_cfg.as_ref().and_then(|c| c.lazarus_dir.clone()));
    // Native-only fallback probing; discover_with itself stays probe-free so
    // the wasm entrypoint only ever uses injected values.
    #[cfg(not(target_family = "wasm"))]
    {
        if fpc_source_dir.is_none() {
            fpc_source_dir = env::probe_fpc_dir();
        }
        if lazarus_dir.is_none() {
            lazarus_dir = lazarus_cfg::probe_lazarus_dir();
        }
    }
    discover_with(
        settings,
        root_uri,
        workspace_folders,
        &EnvSnapshot {
            compiler: env::compiler(),
            fpc_source_dir,
            lazarus_dir,
            lazarus_cfg,
        },
    )
}

/// Run config discovery with explicitly provided environment inputs (no
/// ambient probing beyond the platform defines).
pub fn discover_with(
    settings: &ServerSettings,
    root_uri: Option<&Uri>,
    workspace_folders: &[Uri],
    env: &EnvSnapshot,
) -> ResolvedConfig {
    // 1. Platform defines (FPK/FPC, OS mapping, CPU, FPCTARGET/FPCTARGETCPU).
    // 2. Env fallback: PP -> compiler, FPCDIR -> fpc_source_dir,
    //    LAZARUSDIR -> lazarus_dir.
    let mut cfg = ResolvedConfig {
        defines: env::platform_defines(),
        compiler: env.compiler.clone(),
        fpc_source_dir: env.fpc_source_dir.clone(),
        lazarus_dir: env.lazarus_dir.clone(),
        ..Default::default()
    };

    // 3. Lazarus XML guess: fill unset fields, RealCompiler OS/CPU -> defines.
    if let Some(laz) = &env.lazarus_cfg {
        if cfg.lazarus_dir.is_none() {
            cfg.lazarus_dir = laz.lazarus_dir.clone();
        }
        if cfg.fpc_source_dir.is_none() {
            cfg.fpc_source_dir = laz.fpc_source_dir.clone();
        }
        if cfg.compiler.is_none() {
            cfg.compiler = laz.compiler.clone();
        }
        if let Some(os) = &laz.target_os {
            push_define(&mut cfg.defines, &os.to_uppercase());
        }
        if let Some(cpu) = &laz.target_cpu {
            let up = cpu.to_uppercase();
            push_define(&mut cfg.defines, &up);
            push_define(&mut cfg.defines, &format!("CPU{up}"));
        }
    }

    // -d/-u/-M switches from fpcOptions.
    apply_option_switches(&mut cfg.defines, &settings.fpc_options);

    // 4. ConfigureSingleProject from settings.program (.lpi/.lpk next to the
    //    program path, else the program file itself as a plain project file).
    let mut project = ProjectConfig::default();
    if !settings.program.is_empty() {
        let lazarus_dir = cfg.lazarus_dir.clone();
        configure_single_project(
            Path::new(&settings.program),
            lazarus_dir.as_deref(),
            &mut cfg,
            &mut project,
        );
    }

    // 5. Workspace paths: folders minus excludes + -Fu/-Fi from fpcOptions.
    let folders = if workspace_folders.is_empty() {
        root_uri.cloned().into_iter().collect::<Vec<_>>()
    } else {
        workspace_folders.to_vec()
    };
    let effective = paths::effective_folders(settings, &folders);
    let ws = paths::workspace_paths_from(settings, &effective);

    // 6. Non-recursive workspace scan with scanFilePatterns.
    scan_workspace_folders(&effective, settings, &mut cfg.project_files);

    // 7. Assemble unit/include search paths.
    cfg.unit_paths = ws.unit_paths;
    if let Some(fpc) = &cfg.fpc_source_dir {
        cfg.unit_paths.push(fpc.join("rtl"));
    }
    if let Some(laz) = &cfg.lazarus_dir {
        cfg.unit_paths.push(laz.join("components"));
        cfg.unit_paths.push(laz.join("lcl"));
    }
    cfg.unit_paths.extend(project.unit_paths.iter().cloned());
    cfg.include_paths = ws.include_paths;
    cfg.include_paths
        .extend(project.include_paths.iter().cloned());

    cfg
}

/// Find the project file for `program` (.lpi/.lpk next to the program path, or
/// the program file itself when it is one) and collect its search paths and
/// required-package .lpk files (BFS under the lazarus dir) into `cfg`.
fn configure_single_project(
    program: &Path,
    lazarus_dir: Option<&Path>,
    cfg: &mut ResolvedConfig,
    project: &mut ProjectConfig,
) {
    let ext = program
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let project_file = match ext.as_deref() {
        Some("lpi") | Some("lpk") => Some(program.to_path_buf()),
        _ => {
            let dir = program
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .to_path_buf();
            let stem = program.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let lpi = dir.join(format!("{stem}.lpi"));
            if lpi.is_file() {
                Some(lpi)
            } else {
                let lpk = dir.join(format!("{stem}.lpk"));
                if lpk.is_file() { Some(lpk) } else { None }
            }
        }
    };
    match project_file {
        Some(project_file) => {
            cfg.project_files.push(project_file.clone());
            if let Some(parsed) = project::parse_project_file(&project_file, lazarus_dir) {
                project.unit_paths.extend(parsed.unit_paths.iter().cloned());
                project
                    .include_paths
                    .extend(parsed.include_paths.iter().cloned());
                if let Some(laz) = lazarus_dir {
                    for lpk in project::bfs_required_packages(laz, &parsed.required_packages) {
                        cfg.project_files.push(lpk.clone());
                        if let Some(dep) = project::parse_project_file(&lpk, Some(laz)) {
                            project.unit_paths.extend(dep.unit_paths.iter().cloned());
                            project
                                .include_paths
                                .extend(dep.include_paths.iter().cloned());
                        }
                    }
                }
            }
        }
        None => {
            // Plain project file (.lpr/.dpr/...): no XML to parse.
            cfg.project_files.push(program.to_path_buf());
        }
    }
}

/// Non-recursive scan of the workspace folders with scanFilePatterns into
/// `project_files`. Directories are never entered (ignored dirs included).
fn scan_workspace_folders(
    folders: &[Uri],
    settings: &ServerSettings,
    project_files: &mut Vec<PathBuf>,
) {
    for folder in folders {
        let path = PathBuf::from(folder.path().as_str());
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                // Non-recursive scan: directories (ignored or not) are skipped.
                continue;
            }
            if !entry_path.is_file() {
                continue;
            }
            let Some(name) = entry_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if settings
                .scan_file_patterns
                .iter()
                .any(|pat| glob_match(pat, name))
            {
                project_files.push(entry_path);
            }
        }
    }
}

/// `-d`/`-u`/`-M` switches from fpcOptions applied to the define list.
fn apply_option_switches(defines: &mut Vec<String>, fpc_options: &[String]) {
    for opt in fpc_options {
        if !opt.starts_with('-') {
            continue;
        }
        let Some(flag) = opt.get(1..2) else {
            continue;
        };
        let value = opt.get(2..).unwrap_or("");
        match flag.to_ascii_uppercase().as_str() {
            "D" => push_define(defines, value),
            "U" => defines.retain(|d| !d.eq_ignore_ascii_case(value.trim())),
            "M" => push_define(defines, &format!("MODE_{}", value.trim().to_uppercase())),
            _ => {}
        }
    }
}

fn push_define(defines: &mut Vec<String>, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    if !defines.iter().any(|d| d.eq_ignore_ascii_case(name)) {
        defines.push(name.to_string());
    }
}

fn glob_match(pattern: &str, name: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix('*') {
        name.ends_with(suffix)
    } else {
        pattern == name
    }
}
