# Pascal Oxide

A Pascal language server written in Rust, speaking the [Language Server
Protocol](https://microsoft.github.io/language-server-protocol/). It targets
the Pascal variants supported by [Free Pascal](https://www.freepascal.org/),
including Object Pascal.

## Status

Pre-initial-release: no releases exist yet. The feature set below is the
compatibility target for the initial release; [CHANGELOG.md](CHANGELOG.md)
records what has actually landed.

## Compatibility base

The initial release takes the LSP feature set of
[pascal-language-server](https://github.com/ChemisTechlabs/pascal-language-server)
(pasls) as its compatibility base, so editor integrations configured for pasls
can be pointed at Pascal Oxide:

- `textDocument/completion` (trigger characters `.` and `^`)
- `textDocument/hover`
- `textDocument/signatureHelp` (trigger characters `(`, `)`, `,`)
- `textDocument/definition`, `textDocument/declaration`,
  `textDocument/implementation`, `textDocument/references`
- `textDocument/documentHighlight`
- `textDocument/documentSymbol`, `workspace/symbol`
- `textDocument/rename` (with `textDocument/prepareRename`)
- Parser-based diagnostics
- `workspace/executeCommand` commands: `pasls.completeCode`,
  `pasls.formatCode`, `pasls.invertAssignment`, `pasls.removeUnusedUnits`,
  `pasls.removeEmptyMethods` (each also registered under a `pascaloxide.*`
  alias)
- Server-to-client notification `pasls.inactiveRegions`
- Initialization options with macro expansion (`$(tmpdir)`, `$(root)`)

## Roadmap

Beyond the language server, the project may grow a linter and a formatter.
These are not defined yet; the initial release is the language server only.

## Installation

In Zed, install the `zed-pascal` extension: `pasls` is the default language
server, and `pascaloxide` is available as an alternative (disabled by default
in early versions). Enable it by name in settings:

```json
{
  "languages": {
    "Pascal": {
      "language_servers": ["pascaloxide", "..."]
    }
  }
}
```

For other editors, install from crates.io:

```sh
cargo install pascaloxide
```

Then point the editor's LSP configuration at the `pascaloxide` binary
(stdio transport), e.g. `lsp.pasls.binary.path` in Zed.

## Building

Requires a recent stable Rust toolchain.

```sh
cargo build --release                       # native binary, stdio transport
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2  # pascaloxide.wasm, embedded in the Zed extension
```

## CLI

```sh
pascaloxide                          # LSP server over stdio (or the WIT channel when wasm-embedded)
pascaloxide <method> <jsonfile> ...  # replay each method/jsonfile pair once, then enter the loop
pascaloxide -h | --help              # formatted help (per subcommand: pascaloxide <cmd> --help)
pascaloxide --info                   # env vars, initializationOptions defaults, computed capabilities
```

Flags:

- `-h`, `--help` — print formatted help; with a subcommand
  (`pascaloxide <cmd> --help` or `pascaloxide --help <cmd>`) print per-subcommand
  help
- `--info` — print the environment variables consulted (`PP`, `FPCDIR`,
  `LAZARUSDIR`, `FPCTARGET`, `FPCTARGETCPU`), the initializationOptions
  defaults, and the computed server capabilities

Subcommands:

| Subcommand | Description |
| --- | --- |
| `completions <bash\|zsh\|fish>` | print an embedded shell completion script to stdout |
| `format <file>...` | print each file minimally formatted to stdout (exit 1 on unreadable files) |
| `check <file>...` | syntax-check files; errors as `<file>(<line>,<col>) : <msg>` on stderr, exit 1 on errors |
| `lint <file>...` | lint files — not implemented yet, prints a notice and exits 0 |

Install shell completions:

```sh
pascaloxide completions bash >> ~/.bashrc                                    # bash
pascaloxide completions zsh > _pascaloxide                                   # zsh: place in a directory in $fpath
pascaloxide completions fish > ~/.config/fish/completions/pascaloxide.fish   # fish
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and [AI_POLICY.md](AI_POLICY.md).

## License

BSD 3-Clause, see [LICENSE](LICENSE).
