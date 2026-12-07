//! Environment fallback: PP, FPCDIR, LAZARUSDIR, FPCTARGET, FPCTARGETCPU.
//!
//! When the env vars yield nothing (e.g. a Zed-spawned binary inherits
//! neither FPCDIR nor LAZARUSDIR), the native entrypoint falls back to
//! probing the well-known install roots ([`probe_fpc_dir`]); the wasm
//! entrypoint never probes — paths arrive injected via [`super::discover_with`].

use std::path::{Path, PathBuf};

pub fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn fpc_dir() -> Option<PathBuf> {
    env_var("FPCDIR").map(PathBuf::from)
}

/// Well-known FPCDIR roots, probed (native only) when the FPCDIR env var and
/// the ~/.lazarus XML guess yield nothing. Versioned layouts like
/// `/usr/lib/fpc/3.2.2` are covered because [`probe_fpc_dir_from`] also
/// inspects each root's immediate subdirectories (newest first).
pub fn well_known_fpc_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/usr/lib/fpc"),
        PathBuf::from("/usr/local/lib/fpc"),
        PathBuf::from("/usr/share/fpc"),
        PathBuf::from("/opt/fpc"),
        PathBuf::from("/opt/homebrew/lib/fpc"),
        PathBuf::from("/usr/local/opt/fpc"),
    ];
    if let Some(home) = env_var("HOME").or_else(|| env_var("USERPROFILE")) {
        roots.push(PathBuf::from(home).join("fpc"));
    }
    roots
}

/// Native-only fallback probe for FPCDIR: the first well-known root (or one
/// of its immediate subdirectories) containing `rtl/system.pp`.
#[cfg(not(target_family = "wasm"))]
pub fn probe_fpc_dir() -> Option<PathBuf> {
    probe_fpc_dir_from(&well_known_fpc_roots())
}

/// First root in `roots` — or one of its immediate subdirectories — that
/// contains `rtl/system.pp`, the FPCDIR layout marker.
pub fn probe_fpc_dir_from(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        for cand in with_subdirs(root) {
            if has_rtl_system(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

/// `root` itself followed by its immediate subdirectories, sorted descending
/// by name so versioned dirs (e.g. `3.2.2` over `3.0.4`) are tried first.
pub(crate) fn with_subdirs(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(root) {
        let mut subs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
        out.extend(subs);
    }
    out
}

/// FPCDIR layout marker: an `rtl` directory containing `system.pp`.
pub(crate) fn has_rtl_system(root: &Path) -> bool {
    dir_has_file(&root.join("rtl"), "system.pp")
}

/// True when `dir` contains a regular file named `name` (any casing).
pub(crate) fn dir_has_file(dir: &Path, name: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|e| e.path().is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
}

pub fn lazarus_dir() -> Option<PathBuf> {
    env_var("LAZARUSDIR").map(PathBuf::from)
}

pub fn compiler() -> Option<String> {
    env_var("PP")
}

/// Platform define mapping (PasLS.Parser.pas): LINUX->UNIX, DARWIN->UNIX,
/// FREEBSD/NETBSD->BSD+UNIX, SUNOS->SOLARIS+UNIX, GO32V2->DPMI,
/// AROS/MORPHOS/AMIGA->HASAMIGA, plus CPU64 on 64-bit else CPU32, always
/// FPK, FPC. FPCTARGET/FPCTARGETCPU env defines are merged in (uppercase;
/// FPCTARGETCPU also yields CPU<x>).
pub fn platform_defines() -> Vec<String> {
    platform_defines_from(
        env_var("FPCTARGET").as_deref(),
        env_var("FPCTARGETCPU").as_deref(),
    )
}

/// Testable core of [`platform_defines`]: `fpctarget`/`fpctargetcpu` are the
/// FPCTARGET/FPCTARGETCPU env values (None = unset); the host OS/arch is used
/// when the env target is absent.
pub fn platform_defines_from(fpctarget: Option<&str>, fpctargetcpu: Option<&str>) -> Vec<String> {
    let mut defines: Vec<String> = vec!["FPK".to_string(), "FPC".to_string()];
    let os = fpctarget
        .map(|t| t.to_uppercase())
        .unwrap_or_else(|| host_os_define().to_string());
    push_unique(&mut defines, &os);
    for extra in os_extra_defines(&os) {
        push_unique(&mut defines, extra);
    }
    if cfg!(target_pointer_width = "64") {
        push_unique(&mut defines, "CPU64");
    } else {
        push_unique(&mut defines, "CPU32");
    }
    if let Some(arch) = host_arch_define() {
        push_unique(&mut defines, arch);
    }
    if let Some(cpu) = fpctargetcpu {
        let up = cpu.to_uppercase();
        push_unique(&mut defines, &up);
        push_unique(&mut defines, &format!("CPU{up}"));
    }
    defines
}

/// Extra defines implied by a target OS define.
fn os_extra_defines(os: &str) -> &'static [&'static str] {
    match os {
        "LINUX" | "DARWIN" => &["UNIX"],
        "FREEBSD" | "NETBSD" => &["BSD", "UNIX"],
        "SUNOS" => &["SOLARIS", "UNIX"],
        "GO32V2" => &["DPMI"],
        "AROS" | "MORPHOS" | "AMIGA" => &["HASAMIGA"],
        _ => &[],
    }
}

/// Host target OS as an FPC define name.
fn host_os_define() -> &'static str {
    if cfg!(target_os = "linux") {
        "LINUX"
    } else if cfg!(target_os = "macos") {
        "DARWIN"
    } else if cfg!(target_os = "freebsd") {
        "FREEBSD"
    } else if cfg!(target_os = "netbsd") {
        "NETBSD"
    } else if cfg!(target_os = "solaris") {
        "SUNOS"
    } else if cfg!(target_os = "windows") {
        "WINDOWS"
    } else {
        "UNKNOWN"
    }
}

/// Host target arch as an FPC CPU define name, when known.
fn host_arch_define() -> Option<&'static str> {
    if cfg!(target_arch = "x86_64") {
        Some("CPUX86_64")
    } else if cfg!(target_arch = "aarch64") {
        Some("CPUAARCH64")
    } else if cfg!(target_arch = "x86") {
        Some("CPUI386")
    } else if cfg!(target_arch = "arm") {
        Some("CPUARM")
    } else {
        None
    }
}

fn push_unique(defines: &mut Vec<String>, value: &str) {
    if !defines.iter().any(|d| d.eq_ignore_ascii_case(value)) {
        defines.push(value.to_string());
    }
}
