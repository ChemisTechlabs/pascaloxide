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
  `pasls.removeEmptyMethods`, `pasls.inactiveRegions`
- Initialization options with macro expansion (`$(tmpdir)`, `$(root)`)

## Roadmap

Beyond the language server, the project may grow a linter and a formatter.
These are not defined yet; the initial release is the language server only.

## Building

Requires a recent stable Rust toolchain.

```sh
cargo build --release
```

The server binary is `pascaloxide` and communicates over stdio.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and [AI_POLICY.md](AI_POLICY.md).

## License

BSD 3-Clause, see [LICENSE](LICENSE).
