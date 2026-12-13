# Test fixtures

Pascal sources exercising every feature of this extension: the
tree-sitter-pascal grammar (highlighting, outline, locals, indents,
brackets, textobjects, injections, overrides) and the pasls LSP scenarios
(hover, go-to-definition, references, document/workspace symbols,
diagnostics).

## Layout

| test            | description                                                                                      |
| --------------- | ------------------------------------------------------------------------------------------------ |
| program.pas     | program module, label/const/type/var sections, nested routines                                   |
| statements.pas  | if/while/repeat/for/for-in/case/try/with/raise/goto/asm                                          |
| expressions.pas | all operators, sets, ranges, @/^, in/is/as, inherited, write formats                             |
| literals.pas    | int/hex/float/string/char literals, set/array/record initializers                                |
| library.lpr     | library module, exports (name; index gated off on Darwin)                                        |
| sql-strings.pas | SQL string literals for injections.scm (+ negative case)                                         |
| demo.lpr        | LSP project file tying the unit groups together                                                  |
| unleashed.pas   | Unleashed Pascal dialect: match, async/await, tuples, string interpolation (+ grammar benchmark)  |
| oop/            | declarations.pp + oop-demo.pas (all declaration forms, visibility, properties, helpers)          |
| generics/       | generics_fpc.pp + generics-demo.pas (FPC generic/specialize, constraints, generic routines)      |
| operators/      | operators.pp + operators-demo.pas (operator overloads)                                           |
| hints/          | hints_fpc.pp + hints-demo.pas (calling conventions, external, public name, alias, varargs, cvar) |
| units/          | unit_geometry.pp + program-consumer.pas (all unit sections; cross-unit LSP pair)                 |
| preprocessor/   | preprocessor_unit.pp + preprocessor-demo.pas (IFDEF/ELSE/ENDIF, DEFINE, comment styles)          |
| include/        | include.inc + uses-include.pas (include file with bare definitions)                              |
| delphi/         | not-compiled Delphi/PasCocoa files (see headers)                                                 |

## Provenance

Imported from the
[tree-sitter-pascal](https://github.com/ChemisTechlabs/tree-sitter-pascal)
grammar repository (BSD-3-Clause), rev
`a25e6cd531a16a2a33a5b97b59068b25b24665a6` — byte-identical to upstream except
`expressions.pas` (one trailing-whitespace line inside a comment). All files
have since been reformatted with `pascaloxide format`. One line per group:

- root files (`program.pas`, `statements.pas`, `expressions.pas`, `literals.pas`, `library.lpr`, `sql-strings.pas`, `demo.lpr`, `unleashed.pas`, `justfile`) — upstream `test/fixtures/`, rev a25e6cd…
- `oop/` — upstream `test/fixtures/oop/`, rev a25e6cd…
- `generics/` — upstream `test/fixtures/generics/`, rev a25e6cd…
- `operators/` — upstream `test/fixtures/operators/`, rev a25e6cd…
- `hints/` — upstream `test/fixtures/hints/`, rev a25e6cd…
- `units/` — upstream `test/fixtures/units/`, rev a25e6cd…
- `preprocessor/` — upstream `test/fixtures/preprocessor/`, rev a25e6cd…
- `include/` — upstream `test/fixtures/include/`, rev a25e6cd…
- `delphi/` — upstream `test/fixtures/delphi/`, rev a25e6cd…

`config/` is pascaloxide-local (Lazarus project-config fixtures used by
`tests/config.rs`), not imported from upstream.

## Validating locally

Requires FPC 3.2.2 (`fpc` on PATH) and [just](https://github.com/casey/just).
Run from `test/`:

```sh
just build   # compile every fixture (outputs in .build/)
just clean   # remove .build/
```

`just build` compiles the standalone programs at the root, each unit via its
consumer inside its group directory, and `demo.lpr` with
`-Fuunits -Fuoop -Fuoperators -Fugenerics`. Grammar coverage for the
`delphi/` files and `unleashed.pas` (not FPC 3.2.2-compilable) is validated in
the upstream tree-sitter-pascal repository, not here.

## Groups in detail

| Group         | Covers                                                                                                                                                                                                                                   | Compile                                     |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| oop/          | var/threadvar/const/resourcestring, enum, set, array, file, string[N], proc-ref, pointer, class of, variant record, object, visibility sections, properties (index/stored/default/nodefault), class var, forward, class helper, absolute | `fpc -B oop/oop-demo.pas`                   |
| generics/     | FPC `generic`/`specialize`, constrained generics, generic routines, generic expressions                                                                                                                                                  | `fpc -B generics/generics-demo.pas`         |
| operators/    | FPC operator overloads (+, -, *, =, <>)                                                                                                                                                                                                  | `fpc -B operators/operators-demo.pas`       |
| hints/        | cdecl/stdcall/register, deprecated (plain + message), platform, inline, overload, external name/index, public name, alias chain, bracket hints, varargs, cvar                                                                            | `fpc -B hints/hints-demo.pas`               |
| units/        | unit interface/implementation/initialization/finalization, class, interface GUID; **cross-unit LSP**: go-to-definition/references/hover between the two files                                                                            | `fpc -B units/program-consumer.pas`         |
| preprocessor/ | IFDEF/ELSE/ENDIF around statements and around a whole body, DEFINE, MODE, H+, all 3 comment styles, doc comments                                                                                                                         | `fpc -B preprocessor/preprocessor-demo.pas` |
| include/      | include file with bare definitions, `{$I include.inc}`                                                                                                                                                                                   | `fpc -B include/uses-include.pas`           |

## Not compiled (delphi/, see header comments)

| File                  | Circumstance                                                                   |
| --------------------- | ------------------------------------------------------------------------------ |
| generics-delphi.pas   | Delphi 2009+ generics syntax (FPC 3.2.2 cannot compile)                        |
| lambdas-delphi.pas    | Delphi 2009+ anonymous methods / `reference to`                                |
| inlinevar-delphi.pas  | Delphi 2009+ inline variable declarations                                      |
| rtti-delphi.pas       | Delphi 2010+ custom RTTI attributes, dispinterface, class property, strict     |
| pascocoa.pas          | macOS + FPC PasCocoa (Objective-C bridge): objcclass/objcprotocol/objccategory |
| namespaces-delphi.pas | Delphi namespaced (dotted) unit names                                          |

## LSP (pasls)

Open this directory (or `demo.lpr`) in Zed. The extension spawns `pasls`
(downloaded from ChemisTechlabs/pascal-language-server releases, or from
PATH, or `lsp.pascal.binary.path`). For full semantic analysis set
`lsp.pascal.binary.env` with `PP` (fpc path), `FPCDIR`, `LAZARUSDIR` — see
the extension README. `units/program-consumer.pas` + `units/unit_geometry.pp`
exercise cross-unit go-to-definition/references/hover: keep the pair in the
same directory for this to resolve.
