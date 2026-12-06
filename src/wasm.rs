//! wasm32-wasip2 entrypoint (PLAN.md §0 entrypoints, §8 wasm caveat).
//!
//! Two forms share this binary:
//!
//! - **WASI CLI form (default, this `main`)**: a full CLI mirror of the native
//!   `pascaloxide` binary. Arguments are parsed with `pascaloxide::cli::parse`
//!   and dispatched via `pascaloxide::cli::run`, so `format` / `check` / `lint`
//!   / `completions` / `-h` / `--help` / `--info` and the pasls.lpr-style
//!   `method jsonfile` replay all work under WASI too. With no args it runs the
//!   LSP-over-stdio loop over WASI stdio (spawn the binary through a runtime
//!   with the needed preopened dirs, e.g.
//!   `wasmtime --dir <worktree> --dir <fpcdir> ... pascaloxide-wasm.wasm`).
//! - **WIT component form (`wit-entry` feature)**: in-process hosting receives
//!   transport frames over an in-process channel instead of WASI stdio — see
//!   the `wit_entry` module below.

use pascaloxide::cli;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(parsed) => std::process::exit(cli::run(parsed)),
        Err(e) => {
            eprintln!("pascaloxide-wasm: {e}");
            cli::print_help();
            std::process::exit(2);
        }
    }
}

/// WIT component entry scaffold, compiled only on wasm targets with the
/// `wit-entry` feature (PLAN.md §0 entrypoints, §8 wasm caveat).
///
/// In-process hosting does not go through WASI stdio: the host embeds the
/// component and exchanges transport frames over an in-process channel. The
/// framing itself is unchanged — `Content-Length`-headed JSON-RPC messages as
/// implemented by `pascaloxide::lsp::transport::Transport` (PLAN.md §1
/// transport abstraction) — so the same engine runs on both forms; only the
/// byte source/sink differs (in-process channel vs WASI stdio fds).
#[cfg(all(feature = "wit-entry", target_family = "wasm"))]
mod wit_entry {
    use std::io::{Read, Write};

    /// In-process component entry: run the LSP loop over the host-provided
    /// in-process channel instead of WASI stdio.
    ///
    /// `reader` yields server-bound transport frames and `writer` receives
    /// server->client frames; both carry the same framed JSON-RPC messages as
    /// WASI stdio (see the module docs). `handlers::run` is generic over
    /// `Read + Write`, so the engine is shared verbatim with the CLI form.
    ///
    /// TODO: when a real component binding is required, generate it with
    /// `wit-bindgen` (or `#[component]` macros) from a WIT world describing the
    /// in-process channel and wire this function to the component exports. No
    /// such dependency is added yet — the `wit-entry` feature must compile with
    /// the current manifest — so `entry` is a compiling stub, not yet called
    /// from `main`; the WASI CLI form remains the live entrypoint.
    #[allow(dead_code)]
    pub fn entry<R: Read, W: Write>(reader: R, writer: W) -> std::io::Result<()> {
        pascaloxide::server::handlers::run(reader, writer, &[])
    }
}
