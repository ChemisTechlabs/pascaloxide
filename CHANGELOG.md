# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- Stdio LSP server with tree-sitter Pascal parsing, diagnostics, and inactive regions
- Document symbols (flat and hierarchical) and workspace symbol search
- Definition, declaration, implementation, hover, document highlights, completion, references, and rename
- Execute commands (both `pasls.*` and `pascaloxide.*` aliases), document formatting, invert assignment, and remove unused units
- CLI subcommands: `completions` (embedded bash/zsh/fish scripts), `format` (formatted source to stdout), `check` (syntax errors as `<file>(<line>,<col>) : <msg>`, exit 1 on errors), and `lint` (stub)
- Formatted `-h`/`--help` with per-subcommand help; the env vars / initializationOptions / capabilities dump moved to `--info`
- `textDocument/signatureHelp` handler (triggers `(`, `)`, `,`), `codeAction`/`inlayHint` stubs, and `workspace/applyEdit` requests sent by executeCommand (document version `0`, `nil` for Sublime Text LSP)
- Transport: `Content-Type: application/vscode-jsonrpc; charset=utf-8` header and gzip/deflate `Content-Encoding` support
- Config discovery: env vars, `~/.lazarus`/XDG XML guessing, `.lpi`/`.lpk` parsing with RequiredPkgs BFS, `-Fu`/`-Fi` extraction, platform defines seeding `{$IF}` evaluation
- Semantic engine: unit cache with uses/include resolution, distinct definition/declaration/implementation, `excludeSymbols`/`overloadPolicy`, completion kind mapping with `name($0)` snippets, hover doc comments
- `pascaloxide-wasm` binary for wasm32-wasip2 (WASI CLI form; WIT component entry scaffold behind the `wit-entry` feature)
- Test suites: types/serde absent-vs-null, diagnostics, transport, commands, CLI, config, completion, references
- Removed the GPL-licensed Lazarus `CodeToolManager.pas` parser fixture; Pascal fixtures now come from the BSD-3-Clause tree-sitter-pascal repo or are original (see `tests/fixtures/README.md`)
- Descriptive parse errors (`unexpected <kind> '<text>'`, `expected <kind>`) with source-line caret in `check` output
- Diagnostics republished on `didChange`/`didSave` (`openClose` + `save` advertised); warnings for unused uses-clause units (code 2) and undeclared identifiers (code 3); messages use workspace-relative paths
- Rust-style hover signatures for var/const/type declarations, parameter types (`A: Integer`), and `static` vars; hover docs hint includes the source file
- Completion item `detail` shows the declared type (name and type only; source file stays in the hover hint)
- Definition/references/hover resolve RTL/LCL units via search paths, with native FPCDIR/LAZARUSDIR probing and dotted Delphi-namespace unit names (`A.B` -> `a/b.pas`)
- Pascal fixtures consolidated on the tree-sitter-pascal examples and formatted with `pascaloxide format`
