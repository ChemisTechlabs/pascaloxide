# Fixture provenance and licenses

pascaloxide is BSD 3-Clause. No GPL/LGPL code may be vendored here; FPC/Lazarus
sources are used as reference/spec only (see PLAN.md). Current fixtures:

| File | Origin | License |
| ---- | ------ | ------- |
| `foo.pas` | original, written for this repo | BSD 3-Clause (this project) |
| `lambdas.pas` | source excerpt of `test/corpus/lambdas.txt` from tree-sitter-pascal (ChemisTechlabs, rev a25e6cd) | BSD 3-Clause |
| `declarations.pp` | copy of `test/fixtures/oop/declarations.pp` from tree-sitter-pascal | BSD 3-Clause |
| `preprocessor_unit.pp` | copy of `test/fixtures/preprocessor/preprocessor_unit.pp` from tree-sitter-pascal | BSD 3-Clause |
| `unleashed.pas` | adapted from `test/fixtures/unleashed.pas` from tree-sitter-pascal | BSD 3-Clause |
| `config/` | original minimal samples written for this repo (XML/Pascal syntax formats are not copyrightable) | BSD 3-Clause (this project) |

The GPL-licensed Lazarus `CodeToolManager.pas` previously used as a parser
fixture was removed; do not re-add GPL/LGPL sources.
