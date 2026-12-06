# Contributing

All contributions must comply with [AI_POLICY.md](AI_POLICY.md). In short: AI
tools are welcome, but a human must understand and stand behind every change,
and AI-generated text is not allowed in PR descriptions or review comments.

## What lives where

This repo is the Rust implementation of the Pascal Oxide language server, in a
conventional Cargo layout:

- `Cargo.toml` — crate manifest and dependencies.
- `src/` — library and server binary sources.
- `tests/` — integration tests.
- Root-level Markdown files — project documentation (`README.md`,
  `CHANGELOG.md`, `AI_POLICY.md`, this file).

## Workflow

1. Make your changes, adding or updating tests when the change affects
   behavior.
2. Run the checks before submitting:

   ```sh
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

## Version control

Use `jj` for version control operations; the repository is colocated with Git.

## Commits

Commit messages follow Conventional Commits: `<type>(<scope>): <description>`.

## CHANGELOG

Add entries to [CHANGELOG.md](CHANGELOG.md) under the appropriate section.
Do not hard-wrap lines: keep each entry on a single line, because the release
page renders the extracted section literally.
