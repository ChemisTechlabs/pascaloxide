use std::path::{Path, PathBuf};

use lsp_types::Uri;
use pascaloxide::config::{EnvSnapshot, discover_with, env, lazarus_cfg, paths, project};
use pascaloxide::server::settings::ServerSettings;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config")
}

fn uri(path: &Path) -> Uri {
    format!("file://{}", path.display()).parse().unwrap()
}

#[test]
fn guess_from_extracts_environment_options() {
    let cfg = lazarus_cfg::guess_from(&fixtures()).expect("fixture lazarus config");
    assert_eq!(cfg.lazarus_dir.as_deref(), Some(Path::new("/opt/lazarus")));
    assert_eq!(
        cfg.fpc_source_dir.as_deref(),
        Some(Path::new("/opt/fpc/src"))
    );
    assert_eq!(cfg.compiler.as_deref(), Some("/usr/bin/fpc"));
}

#[test]
fn guess_from_extracts_real_compiler_target() {
    let cfg = lazarus_cfg::guess_from(&fixtures()).expect("fixture lazarus config");
    assert_eq!(cfg.target_os.as_deref(), Some("linux"));
    assert_eq!(cfg.target_cpu.as_deref(), Some("x86_64"));
}

#[test]
fn guess_from_without_xml_files_returns_none() {
    assert!(lazarus_cfg::guess_from(&fixtures().join("project")).is_none());
}

#[test]
fn parse_project_file_extracts_search_paths_and_packages() {
    let dir = fixtures();
    let lpi = dir.join("project/sample.lpi");
    let laz = dir.join("lazarus");
    let proj = dir.join("project");
    let pc = project::parse_project_file(&lpi, Some(&laz)).expect("parse sample.lpi");
    assert!(pc.unit_paths.contains(&proj.join("src")));
    assert!(pc.unit_paths.contains(&laz.join("lcl/units")));
    assert!(pc.include_paths.contains(&proj.join("inc")));
    assert_eq!(pc.required_packages, vec!["LCL".to_string()]);
}

#[test]
fn bfs_required_packages_finds_lpk_files_in_order() {
    let laz = fixtures().join("lazarus");
    let lpks = project::bfs_required_packages(&laz, &["LCL".to_string()]);
    let names: Vec<String> = lpks
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["lcl.lpk", "fcl.lpk"]);
}

#[test]
fn fpc_option_paths_extracts_unit_and_include_flags() {
    let opts = vec![
        "-Fu/units".to_string(),
        "-Fi/inc".to_string(),
        "-FuFi/both".to_string(),
        "-I/other-inc".to_string(),
        "-Fu\"/spaced units\"".to_string(),
        "-fu/lowercase".to_string(),
        "-dSOME_DEFINE".to_string(),
        "plain".to_string(),
    ];
    let (units, includes) = paths::fpc_option_paths(&opts);
    assert_eq!(
        units,
        vec![
            PathBuf::from("/units"),
            PathBuf::from("/both"),
            PathBuf::from("/spaced units"),
            PathBuf::from("/lowercase"),
        ]
    );
    assert_eq!(
        includes,
        vec![
            PathBuf::from("/inc"),
            PathBuf::from("/both"),
            PathBuf::from("/other-inc"),
        ]
    );
}

#[test]
fn platform_defines_always_include_fpk_and_fpc() {
    let defs = env::platform_defines_from(None, None);
    assert!(defs.iter().any(|d| d == "FPK"));
    assert!(defs.iter().any(|d| d == "FPC"));
    if cfg!(target_pointer_width = "64") {
        assert!(defs.iter().any(|d| d == "CPU64"));
    } else {
        assert!(defs.iter().any(|d| d == "CPU32"));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn platform_defines_linux_mapping() {
    let defs = env::platform_defines_from(None, None);
    for expected in ["LINUX", "UNIX"] {
        assert!(
            defs.iter().any(|d| d == expected),
            "missing define {expected}"
        );
    }
}

#[test]
fn platform_defines_target_env_overrides_and_mappings() {
    let defs = env::platform_defines_from(Some("darwin"), Some("x86_64"));
    assert!(defs.iter().any(|d| d == "DARWIN"));
    assert!(defs.iter().any(|d| d == "UNIX"));
    assert!(defs.iter().any(|d| d == "X86_64"));
    assert!(defs.iter().any(|d| d == "CPUX86_64"));

    let defs = env::platform_defines_from(Some("freebsd"), None);
    assert!(defs.iter().any(|d| d == "BSD") && defs.iter().any(|d| d == "UNIX"));

    let defs = env::platform_defines_from(Some("netbsd"), None);
    assert!(defs.iter().any(|d| d == "BSD") && defs.iter().any(|d| d == "UNIX"));

    let defs = env::platform_defines_from(Some("sunos"), None);
    assert!(defs.iter().any(|d| d == "SOLARIS") && defs.iter().any(|d| d == "UNIX"));

    let defs = env::platform_defines_from(Some("go32v2"), None);
    assert!(defs.iter().any(|d| d == "DPMI"));

    let defs = env::platform_defines_from(Some("aros"), None);
    assert!(defs.iter().any(|d| d == "HASAMIGA"));
}

#[test]
fn is_ignored_dir_cases() {
    for name in [".git", ".hidden", "backup", "lib", "foo.dsym", "Bar.app"] {
        assert!(paths::is_ignored_dir(name), "{name} should be ignored");
    }
    for name in ["src", "tests", "librarian", "backup2"] {
        assert!(!paths::is_ignored_dir(name), "{name} should not be ignored");
    }
}

#[test]
fn discover_with_program_fixture_yields_project_files_and_paths() {
    let dir = fixtures();
    let proj = dir.join("project");
    let laz = dir.join("lazarus");
    let fpc = dir.join("fpc");
    let settings = ServerSettings {
        program: proj.join("sample.lpi").to_string_lossy().into_owned(),
        fpc_options: vec!["-Fu/extra/units".to_string(), "-Fi/extra/inc".to_string()],
        ..Default::default()
    };
    let folders = vec![uri(&proj)];
    let env = EnvSnapshot {
        compiler: Some("/usr/bin/fpc".to_string()),
        fpc_source_dir: Some(fpc.clone()),
        lazarus_dir: Some(laz.clone()),
        lazarus_cfg: lazarus_cfg::guess_from(&dir),
    };
    let cfg = discover_with(&settings, None, &folders, &env);

    // Project files: the .lpi, BFS package .lpk files, and the non-recursive
    // workspace scan (top-level sources only; src/ and inc/ are not entered).
    assert!(cfg.project_files.contains(&proj.join("sample.lpi")));
    assert!(cfg.project_files.contains(&laz.join("lcl/lcl.lpk")));
    assert!(cfg.project_files.contains(&laz.join("fcl/fcl.lpk")));
    assert!(cfg.project_files.contains(&proj.join("sample.lpr")));
    assert!(!cfg.project_files.contains(&proj.join("src/unit1.pas")));
    assert!(!cfg.project_files.contains(&proj.join("inc/header.inc")));

    // Unit paths: -Fu, workspace folder, FPCDIR rtl, LAZARUSDIR components/lcl,
    // project unit paths ($(LazarusDir) expanded).
    assert!(cfg.unit_paths.contains(&PathBuf::from("/extra/units")));
    assert!(cfg.unit_paths.contains(&proj));
    assert!(cfg.unit_paths.contains(&fpc.join("rtl")));
    assert!(cfg.unit_paths.contains(&laz.join("components")));
    assert!(cfg.unit_paths.contains(&laz.join("lcl")));
    assert!(cfg.unit_paths.contains(&proj.join("src")));
    assert!(cfg.unit_paths.contains(&laz.join("lcl/units")));
    assert!(cfg.unit_paths.contains(&laz.join("lcl/interfaces")));

    // Include paths: -Fi, workspace folder, project include paths.
    assert!(cfg.include_paths.contains(&PathBuf::from("/extra/inc")));
    assert!(cfg.include_paths.contains(&proj.join("inc")));
    assert!(cfg.include_paths.contains(&laz.join("lcl/include")));

    // Defines: platform defines + fpcdefines.xml target (linux fixture).
    assert!(cfg.defines.iter().any(|d| d == "FPK"));
    assert!(cfg.defines.iter().any(|d| d == "FPC"));
    assert!(cfg.defines.iter().any(|d| d == "LINUX"));
    assert!(cfg.defines.iter().any(|d| d == "CPUX86_64"));

    assert_eq!(cfg.compiler.as_deref(), Some("/usr/bin/fpc"));
    assert_eq!(cfg.fpc_source_dir.as_deref(), Some(fpc.as_path()));
    assert_eq!(cfg.lazarus_dir.as_deref(), Some(laz.as_path()));
}

#[test]
fn discover_finds_lpi_next_to_program_path() {
    let dir = fixtures();
    let proj = dir.join("project");
    let settings = ServerSettings {
        program: proj.join("sample.lpr").to_string_lossy().into_owned(),
        ..Default::default()
    };
    let cfg = discover_with(&settings, None, &[], &EnvSnapshot::default());
    assert!(cfg.project_files.contains(&proj.join("sample.lpi")));
    assert!(cfg.unit_paths.contains(&proj.join("src")));
}

#[test]
fn discover_with_plain_lpr_program_uses_it_as_project_file() {
    let dir = fixtures();
    let proj = dir.join("project");
    let settings = ServerSettings {
        program: proj.join("plain.lpr").to_string_lossy().into_owned(),
        ..Default::default()
    };
    let cfg = discover_with(&settings, None, &[], &EnvSnapshot::default());
    assert_eq!(cfg.project_files, vec![proj.join("plain.lpr")]);
    assert!(cfg.unit_paths.is_empty());
}

#[test]
fn discover_applies_fpc_option_switches_to_defines() {
    let settings = ServerSettings {
        fpc_options: vec![
            "-dMYDEFINE".to_string(),
            "-uFPK".to_string(),
            "-Mdelphi".to_string(),
        ],
        ..Default::default()
    };
    let cfg = discover_with(&settings, None, &[], &EnvSnapshot::default());
    assert!(cfg.defines.iter().any(|d| d == "MYDEFINE"));
    assert!(cfg.defines.iter().any(|d| d == "MODE_DELPHI"));
    assert!(!cfg.defines.iter().any(|d| d == "FPK"));
    assert!(cfg.defines.iter().any(|d| d == "FPC"));
}
