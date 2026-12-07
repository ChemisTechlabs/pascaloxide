//! Native CLI (PLAN.md §2): subcommands, flags, and the pasls.lpr-style
//! `method jsonfile` pair replay before the stdio LSP loop.

pub mod completions;

use std::io::Write;

use crate::features::format::minimal_format;
use crate::features::general;
use crate::server::handlers;
use crate::server::settings::ServerSettings;

#[derive(Debug, PartialEq)]
pub enum Cli {
    /// `-h` / `--help`
    Help,
    /// `<cmd> --help` or `--help <cmd>`
    HelpFor(String),
    /// `--info`: env vars, initializationOptions defaults, computed capabilities
    Info,
    /// `completions <bash|zsh|fish>`
    Completions(String),
    /// `format <file>...`
    Format(Vec<String>),
    /// `check <file>...`
    Check(Vec<String>),
    /// `lint <file>...`
    Lint(Vec<String>),
    /// default: LSP loop over stdio, replaying `method jsonfile` pairs first
    Lsp(Vec<(String, String)>),
}

pub const SUBCOMMANDS: [&str; 4] = ["completions", "format", "check", "lint"];

/// Short usage line printed to stderr on CLI parse errors.
pub const USAGE_LINE: &str = "Usage: pascaloxide [-h|--help] [--info] | <completions|format|check|lint> [ARGS]... | <METHOD> <JSONFILE> ...";

pub fn parse(args: &[String]) -> Result<Cli, String> {
    if args.is_empty() {
        return Ok(Cli::Lsp(Vec::new()));
    }
    match args[0].as_str() {
        "-h" | "--help" => {
            if args.len() > 1 {
                Ok(Cli::HelpFor(args[1].clone()))
            } else {
                Ok(Cli::Help)
            }
        }
        "--info" => Ok(Cli::Info),
        "completions" => {
            if args.len() < 2 {
                return Err("completions requires a shell: bash, zsh or fish".to_string());
            }
            Ok(Cli::Completions(args[1].clone()))
        }
        "format" | "check" | "lint" => {
            let files = args[1..].to_vec();
            if files.iter().any(|f| f == "-h" || f == "--help") {
                return Ok(Cli::HelpFor(args[0].clone()));
            }
            if files.is_empty() {
                return Err(format!("{} requires at least one file", args[0]));
            }
            Ok(match args[0].as_str() {
                "format" => Cli::Format(files),
                "check" => Cli::Check(files),
                _ => Cli::Lint(files),
            })
        }
        _ => {
            if !args.len().is_multiple_of(2) {
                return Err(format!(
                    "expected `method jsonfile` pairs, got {} args",
                    args.len()
                ));
            }
            Ok(Cli::Lsp(
                args.chunks(2)
                    .map(|c| (c[0].clone(), c[1].clone()))
                    .collect(),
            ))
        }
    }
}

pub fn print_info() {
    write_info(&mut std::io::stdout().lock());
}

fn write_info(out: &mut dyn Write) {
    let settings = ServerSettings::default();
    let _ = writeln!(out, "Environment variables:");
    for var in ["PP", "FPCDIR", "LAZARUSDIR", "FPCTARGET", "FPCTARGETCPU"] {
        let _ = writeln!(
            out,
            "  {var} = {}",
            std::env::var(var).unwrap_or_else(|_| "<unset>".to_string())
        );
    }
    let _ = writeln!(out, "\ninitializationOptions (defaults):");
    let _ = writeln!(
        out,
        "{}",
        serde_json::to_string_pretty(&settings).unwrap_or_else(|_| "{}".to_string())
    );
    let _ = writeln!(out, "\nCapabilities:");
    let _ = writeln!(
        out,
        "{}",
        serde_json::to_string_pretty(&general::capabilities()).unwrap_or_else(|_| "{}".to_string())
    );
}

pub fn print_help() {
    write_help(&mut std::io::stdout().lock());
}

fn write_help(out: &mut dyn Write) {
    let _ = writeln!(
        out,
        "pascaloxide — Pascal language server (pasls-compatible)\n"
    );
    let _ = writeln!(out, "USAGE:");
    let _ = writeln!(
        out,
        "    pascaloxide [FLAGS | SUBCOMMAND [ARGS]... | METHOD JSONFILE ...]\n"
    );
    let _ = writeln!(out, "SYNOPSIS:");
    let _ = writeln!(
        out,
        "    pascaloxide                        run the LSP server over stdio"
    );
    let _ = writeln!(
        out,
        "    pascaloxide METHOD JSONFILE ...    replay each method/jsonfile pair once, then enter the stdio LSP loop"
    );
    let _ = writeln!(
        out,
        "    pascaloxide SUBCOMMAND [ARGS]...   run a subcommand (see below)\n"
    );
    let _ = writeln!(out, "FLAGS:");
    let _ = writeln!(
        out,
        "    -h, --help     print this help; with a subcommand (`pascaloxide <cmd> --help`"
    );
    let _ = writeln!(
        out,
        "                   or `pascaloxide --help <cmd>`) print subcommand help"
    );
    let _ = writeln!(
        out,
        "    --info         print env vars, initializationOptions defaults, and computed capabilities\n"
    );
    let _ = writeln!(out, "SUBCOMMANDS:");
    let _ = writeln!(
        out,
        "    completions <bash|zsh|fish>   print an embedded shell completion script to stdout"
    );
    let _ = writeln!(
        out,
        "    format <file>...              print each file minimally formatted to stdout"
    );
    let _ = writeln!(
        out,
        "    check <file>...               syntax-check files; errors as `<file>(<line>,<col>) : <msg>`"
    );
    let _ = writeln!(
        out,
        "                                  on stderr, each followed by the source line and a caret;"
    );
    let _ = writeln!(
        out,
        "                                  exit code 1 on errors"
    );
    let _ = writeln!(
        out,
        "    lint <file>...                lint files (not implemented yet; exits 0)\n"
    );
    let _ = writeln!(out, "EXAMPLES:");
    let _ = writeln!(out, "    pascaloxide --info");
    let _ = writeln!(out, "    pascaloxide --help format");
    let _ = writeln!(out, "    pascaloxide completions zsh > _pascaloxide");
    let _ = writeln!(out, "    pascaloxide format src/unit1.pas");
    let _ = writeln!(out, "    pascaloxide check src/unit1.pas src/unit2.pas");
    let _ = writeln!(
        out,
        "    pascaloxide initialize init.json shutdown exit.json\n"
    );
    let _ = writeln!(out, "NOTE:");
    let _ = writeln!(
        out,
        "    Without a subcommand or flag, arguments are `method jsonfile` pairs (pasls.lpr"
    );
    let _ = writeln!(
        out,
        "    behavior): each JSON file is sent once as a request before the stdio loop starts."
    );
    let _ = writeln!(
        out,
        "    --info prints the environment variables consulted (PP, FPCDIR, LAZARUSDIR,"
    );
    let _ = writeln!(
        out,
        "    FPCTARGET, FPCTARGETCPU), the initializationOptions defaults, and the computed"
    );
    let _ = writeln!(out, "    server capabilities.");
}

/// Per-subcommand help text, or `None` for an unknown subcommand.
fn subcommand_help(cmd: &str) -> Option<String> {
    let text = match cmd {
        "completions" => {
            "Usage: pascaloxide completions <bash|zsh|fish>\n\
             \n\
             Print an embedded hand-written shell completion script for pascaloxide to stdout.\n\
             \n\
             Arguments:\n\
             \x20   <shell>    the shell to generate completions for: bash, zsh or fish\n\
             \n\
             Examples:\n\
             \x20   pascaloxide completions bash >> ~/.bashrc\n\
             \x20   pascaloxide completions zsh > _pascaloxide    # place in a directory in $fpath\n\
             \x20   pascaloxide completions fish > ~/.config/fish/completions/pascaloxide.fish\n\
             \n\
             An unknown shell is an error (exit code 2)."
        }
        "format" => {
            "Usage: pascaloxide format <file>...\n\
             \n\
             Print each Pascal source file minimally formatted to stdout.\n\
             \n\
             Arguments:\n\
             \x20   <file>...    Pascal source files to format (*.pas, *.pp, *.p, *.inc, *.lpr, *.dpr)\n\
             \n\
             Examples:\n\
             \x20   pascaloxide format src/unit1.pas\n\
             \x20   pascaloxide format src/*.pas\n\
             \n\
             Unreadable files are reported on stderr and the exit code is 1."
        }
        "check" => {
            "Usage: pascaloxide check <file>...\n\
             \n\
             Syntax-check each Pascal source file; every error is printed to stderr as\n\
             `<file>(<line>,<col>) : <message>` (at most 50 errors per file), each followed\n\
             by the offending source line and a caret line pointing at the error column.\n\
             \n\
             Arguments:\n\
             \x20   <file>...    Pascal source files to check\n\
             \n\
             Examples:\n\
             \x20   pascaloxide check src/unit1.pas\n\
             \x20   pascaloxide check src/*.pas\n\
             \n\
             Exit code is 1 if any file has errors or cannot be read, 0 otherwise."
        }
        "lint" => {
            "Usage: pascaloxide lint <file>...\n\
             \n\
             Lint Pascal source files. Not implemented yet: prints a notice on stderr and\n\
             exits 0 (the linter lands later, per PLAN.md).\n\
             \n\
             Arguments:\n\
             \x20   <file>...    Pascal source files to lint\n\
             \n\
             Examples:\n\
             \x20   pascaloxide lint src/unit1.pas"
        }
        _ => return None,
    };
    Some(text.to_string())
}

pub fn run(cli: Cli) -> i32 {
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    run_with(cli, &mut stdout.lock(), &mut stderr.lock())
}

/// `run` with explicit output streams, so tests can capture stdout/stderr.
pub fn run_with(cli: Cli, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match cli {
        Cli::Help => {
            write_help(out);
            0
        }
        Cli::HelpFor(cmd) => match subcommand_help(&cmd) {
            Some(text) => {
                let _ = writeln!(out, "{text}");
                0
            }
            None => {
                let _ = writeln!(err, "pascaloxide: unknown subcommand `{cmd}`");
                let _ = writeln!(err, "{USAGE_LINE}");
                2
            }
        },
        Cli::Info => {
            write_info(out);
            0
        }
        Cli::Completions(shell) => match completions::script(&shell) {
            Some(script) => {
                let _ = write!(out, "{script}");
                0
            }
            None => {
                let _ = writeln!(
                    err,
                    "pascaloxide: unknown shell `{shell}` (expected bash, zsh or fish)"
                );
                2
            }
        },
        Cli::Format(files) => {
            let mut status = 0;
            for file in &files {
                match std::fs::read_to_string(file) {
                    Ok(text) => {
                        let _ = out.write_all(minimal_format(&text).as_bytes());
                    }
                    Err(e) => {
                        let _ = writeln!(err, "pascaloxide: cannot read {file}: {e}");
                        status = 1;
                    }
                }
            }
            status
        }
        Cli::Check(files) => {
            let mut status = 0;
            for file in &files {
                match std::fs::read_to_string(file) {
                    Ok(text) => {
                        let (_, errors) = crate::pascal::parse::parse(&text);
                        if !errors.is_empty() {
                            status = 1;
                        }
                        for e in &errors {
                            let _ = writeln!(err, "{file}({},{}) : {}", e.line, e.col, e.message);
                            // CLI-only context: the offending source line with a
                            // caret under the error column (LSP diagnostics stay
                            // single-line `<file>(<line>,<col>) : <msg>`).
                            if let Some(line) = text.lines().nth(e.line) {
                                let _ = writeln!(err, "{line}");
                                let _ = writeln!(err, "{}^", " ".repeat(e.col));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = writeln!(err, "pascaloxide: cannot read {file}: {e}");
                        status = 1;
                    }
                }
            }
            status
        }
        Cli::Lint(_) => {
            let _ = writeln!(err, "pascaloxide: lint is not implemented yet");
            0
        }
        Cli::Lsp(pairs) => {
            let mut initial = Vec::new();
            for (method, file) in &pairs {
                match std::fs::read_to_string(file) {
                    Ok(text) => match serde_json::from_str(&text) {
                        Ok(value) => initial.push((method.clone(), value)),
                        Err(e) => {
                            let _ = writeln!(err, "pascaloxide: invalid json in {file}: {e}");
                        }
                    },
                    Err(e) => {
                        let _ = writeln!(err, "pascaloxide: cannot read {file}: {e}");
                    }
                }
            }
            let stdin = std::io::stdin();
            match handlers::run(stdin.lock(), &mut *out, &initial) {
                Ok(()) => 0,
                Err(e) => {
                    let _ = writeln!(err, "pascaloxide: {e}");
                    1
                }
            }
        }
    }
}
