use pascaloxide::cli::{self, Cli};

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// Run a CLI action capturing stdout/stderr, returning (exit code, out, err).
fn run_capture(cli: Cli) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = cli::run_with(cli, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// Write `contents` to a unique temp file and return its path.
fn temp_pascal(name: &str, contents: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "pascaloxide-cli-test-{}-{name}.pas",
        std::process::id()
    ));
    std::fs::write(&path, contents).unwrap();
    path.to_string_lossy().into_owned()
}

// --- parse() ---

#[test]
fn parse_no_args_runs_lsp_loop() {
    assert_eq!(cli::parse(&args(&[])), Ok(Cli::Lsp(vec![])));
}

#[test]
fn parse_help_flags() {
    assert_eq!(cli::parse(&args(&["-h"])), Ok(Cli::Help));
    assert_eq!(cli::parse(&args(&["--help"])), Ok(Cli::Help));
}

#[test]
fn parse_help_for_subcommand() {
    assert_eq!(
        cli::parse(&args(&["--help", "format"])),
        Ok(Cli::HelpFor("format".to_string()))
    );
    assert_eq!(
        cli::parse(&args(&["-h", "completions"])),
        Ok(Cli::HelpFor("completions".to_string()))
    );
    assert_eq!(
        cli::parse(&args(&["check", "--help"])),
        Ok(Cli::HelpFor("check".to_string()))
    );
    assert_eq!(
        cli::parse(&args(&["lint", "-h"])),
        Ok(Cli::HelpFor("lint".to_string()))
    );
}

#[test]
fn parse_info() {
    assert_eq!(cli::parse(&args(&["--info"])), Ok(Cli::Info));
}

#[test]
fn parse_completions() {
    assert_eq!(
        cli::parse(&args(&["completions", "bash"])),
        Ok(Cli::Completions("bash".to_string()))
    );
    assert!(cli::parse(&args(&["completions"])).is_err());
}

#[test]
fn parse_file_subcommands() {
    assert_eq!(
        cli::parse(&args(&["format", "a.pas", "b.pas"])),
        Ok(Cli::Format(vec!["a.pas".to_string(), "b.pas".to_string()]))
    );
    assert_eq!(
        cli::parse(&args(&["check", "a.pas"])),
        Ok(Cli::Check(vec!["a.pas".to_string()]))
    );
    assert_eq!(
        cli::parse(&args(&["lint", "a.pas", "b.pp"])),
        Ok(Cli::Lint(vec!["a.pas".to_string(), "b.pp".to_string()]))
    );
    assert!(cli::parse(&args(&["format"])).is_err());
    assert!(cli::parse(&args(&["check"])).is_err());
    assert!(cli::parse(&args(&["lint"])).is_err());
}

#[test]
fn parse_method_jsonfile_pairs() {
    assert_eq!(
        cli::parse(&args(&["initialize", "init.json", "shutdown", "exit.json"])),
        Ok(Cli::Lsp(vec![
            ("initialize".to_string(), "init.json".to_string()),
            ("shutdown".to_string(), "exit.json".to_string()),
        ]))
    );
}

#[test]
fn parse_odd_arg_count_is_an_error() {
    assert!(cli::parse(&args(&["initialize"])).is_err());
    assert!(cli::parse(&args(&["initialize", "a.json", "shutdown"])).is_err());
}

// --- run(): help ---

#[test]
fn help_is_formatted() {
    let (code, out, _) = run_capture(Cli::Help);
    assert_eq!(code, 0);
    for needle in [
        "USAGE:",
        "SYNOPSIS:",
        "FLAGS:",
        "SUBCOMMANDS:",
        "EXAMPLES:",
        "-h, --help",
        "--info",
        "completions",
        "format",
        "check",
        "lint",
        "initializationOptions",
        "capabilities",
    ] {
        assert!(
            out.contains(needle),
            "help output missing {needle:?}:\n{out}"
        );
    }
}

#[test]
fn help_for_each_subcommand() {
    for cmd in cli::SUBCOMMANDS {
        let (code, out, _) = run_capture(Cli::HelpFor(cmd.to_string()));
        assert_eq!(code, 0, "{cmd}");
        assert!(out.contains("Usage:"), "{cmd}:\n{out}");
        assert!(out.contains(cmd), "{cmd}:\n{out}");
        assert!(out.contains("Examples:"), "{cmd}:\n{out}");
    }
}

#[test]
fn help_for_unknown_subcommand_exits_2() {
    let (code, _, err) = run_capture(Cli::HelpFor("bogus".to_string()));
    assert_eq!(code, 2);
    assert!(err.contains("unknown subcommand"), "{err}");
    assert_eq!(cli::run(Cli::HelpFor("bogus".to_string())), 2);
}

// --- run(): completions ---

#[test]
fn completions_print_scripts_for_each_shell() {
    for (shell, marker, flags) in [
        (
            "bash",
            "complete -F _pascaloxide pascaloxide",
            ["-h", "--help", "--info"],
        ),
        ("zsh", "#compdef", ["-h", "--help", "--info"]),
        (
            "fish",
            "complete -c pascaloxide",
            ["-s h", "-l help", "-l info"],
        ),
    ] {
        let (code, out, err) = run_capture(Cli::Completions(shell.to_string()));
        assert_eq!(code, 0, "{shell}: {err}");
        assert!(!out.is_empty(), "{shell}");
        assert!(out.contains(marker), "{shell}: missing {marker:?}:\n{out}");
        for needle in ["completions", "format", "check", "lint"]
            .into_iter()
            .chain(flags)
        {
            assert!(out.contains(needle), "{shell}: missing {needle:?}:\n{out}");
        }
    }
}

#[test]
fn completions_zsh_uses_arguments() {
    let (_, out, _) = run_capture(Cli::Completions("zsh".to_string()));
    assert!(out.contains("_arguments"), "{out}");
}

#[test]
fn completions_fish_uses_subcommand_checks() {
    let (_, out, _) = run_capture(Cli::Completions("fish".to_string()));
    assert!(out.contains("__fish_use_subcommand"), "{out}");
}

#[test]
fn completions_invalid_shell_exits_2() {
    let (code, _, err) = run_capture(Cli::Completions("tcsh".to_string()));
    assert_eq!(code, 2);
    assert!(err.contains("unknown shell"), "{err}");
    assert_eq!(cli::run(Cli::Completions("tcsh".to_string())), 2);
}

// --- run(): format ---

#[test]
fn format_prints_indented_output() {
    let path = temp_pascal("format", "program P;\nbegin\nx := 1;\nend.\n");
    let (code, out, err) = run_capture(Cli::Format(vec![path.clone()]));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("program P;\n"), "{out}");
    assert!(out.contains("begin\n"), "{out}");
    assert!(out.contains("  x := 1;\n"), "{out}");
    assert!(out.contains("end.\n"), "{out}");
}

#[test]
fn format_missing_file_exits_1() {
    let path = temp_pascal("format-missing", "program P;\nbegin\nend.\n");
    let _ = std::fs::remove_file(&path);
    let (code, _, err) = run_capture(Cli::Format(vec![path.clone()]));
    assert_eq!(code, 1);
    assert!(err.contains("cannot read"), "{err}");
    assert!(err.contains(&path), "{err}");
}

// --- run(): check ---

#[test]
fn check_valid_source_exits_0() {
    assert_eq!(
        cli::run(Cli::Check(vec!["tests/fixtures/program.pas".to_string()])),
        0
    );
    let path = temp_pascal("check-valid", "program P;\nbegin\nend.\n");
    let (code, _, err) = run_capture(Cli::Check(vec![path.clone()]));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
}

#[test]
fn check_broken_source_exits_1_with_position_message() {
    let path = temp_pascal("check-broken", "program Broken;\nbegin\n  x := ;\nend.\n");
    let (code, _, err) = run_capture(Cli::Check(vec![path.clone()]));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 1);
    assert!(err.contains(&format!("{path}(")), "{err}");
    assert!(err.contains(" : "), "{err}");
    // `<file>(<line>,<col>) : <msg>` — line/col are numeric
    let Some(start) = err.find(&format!("{path}(")) else {
        panic!("{err}");
    };
    let rest = &err[start + path.len() + 1..];
    let close = rest.find(')').expect(rest);
    let coords = &rest[..close];
    let (line, col) = coords.split_once(',').expect(coords);
    assert!(line.chars().all(|c| c.is_ascii_digit()), "{coords}");
    assert!(col.chars().all(|c| c.is_ascii_digit()), "{coords}");
    assert_eq!(cli::run(Cli::Check(vec![path])), 1);
}

#[test]
fn check_missing_file_exits_1() {
    let (code, _, err) = run_capture(Cli::Check(vec![
        "tests/fixtures/does-not-exist.pas".to_string(),
    ]));
    assert_eq!(code, 1);
    assert!(err.contains("cannot read"), "{err}");
}

#[test]
fn check_broken_source_prints_source_line_and_caret_on_stderr() {
    let src = "program Broken;\nbegin\n  x := ;\nend.\n";
    let path = temp_pascal("check-caret", src);
    let (code, _, err) = run_capture(Cli::Check(vec![path.clone()]));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 1);
    // envelope line is unchanged: `<file>(<line>,<col>) : <msg>`
    assert!(
        err.contains(&format!("{path}(2,4) : unexpected kAssign ':='")),
        "{err}"
    );
    // CLI-only extras: the offending source line, then a caret under col 4.
    let lines: Vec<&str> = err.lines().collect();
    let at = lines
        .iter()
        .position(|l| *l == "  x := ;")
        .expect("source line printed under the error");
    assert_eq!(
        lines.get(at + 1).copied(),
        Some("    ^"),
        "caret line under the error column: {err}"
    );
    assert!(
        err.lines().any(|l| l.ends_with('^')),
        "caret line on stderr: {err}"
    );
}

// --- run(): lint ---

#[test]
fn lint_is_a_recognized_stub() {
    let (code, _, err) = run_capture(Cli::Lint(vec!["a.pas".to_string()]));
    assert_eq!(code, 0);
    assert!(err.contains("not implemented yet"), "{err}");
    assert_eq!(cli::run(Cli::Lint(vec!["a.pas".to_string()])), 0);
}

// --- run(): info ---

#[test]
fn info_prints_env_init_options_and_capabilities() {
    let (code, out, _) = run_capture(Cli::Info);
    assert_eq!(code, 0);
    assert!(out.contains("Environment variables:"), "{out}");
    assert!(out.contains("PP"), "{out}");
    assert!(out.contains("initializationOptions"), "{out}");
    assert!(out.contains("Capabilities"), "{out}");
}
