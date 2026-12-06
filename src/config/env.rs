//! Environment fallback: PP, FPCDIR, LAZARUSDIR, FPCTARGET, FPCTARGETCPU.

use std::path::PathBuf;

pub fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn fpc_dir() -> Option<PathBuf> {
    env_var("FPCDIR").map(PathBuf::from)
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
