use pascaloxide::server::handlers;
use serde_json::{Value, json};

fn frame(message: &Value) -> Vec<u8> {
    let text = serde_json::to_string(message).unwrap();
    format!("Content-Length: {}\r\n\r\n{}", text.len(), text).into_bytes()
}

fn run_session(messages: &[Value]) -> String {
    let mut input = Vec::new();
    for m in messages {
        input.extend(frame(m));
    }
    let mut output = Vec::new();
    handlers::run(&input[..], &mut output, &[]).unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn handshake_initialize_shutdown_exit() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "processId": null,
            "rootUri": "file:///tmp/project",
            "capabilities": {}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "shutdown"}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(
        out.contains("\"id\":1"),
        "response to initialize missing: {out}"
    );
    assert!(
        out.contains("textDocumentSync"),
        "capabilities missing: {out}"
    );
    assert!(
        out.contains("\"id\":2"),
        "response to shutdown missing: {out}"
    );
}

#[test]
fn request_before_initialize_is_rejected() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 9, "method": "shutdown"}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(out.contains("-32002"), "expected -32002: {out}");
}

#[test]
fn did_open_publishes_diagnostics_for_broken_source() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {
                "uri": "file:///tmp/broken.pas",
                "languageId": "pascal",
                "version": 1,
                "text": "program Broken;\nbegin\n  x := ;\nend.\n"
            }
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(
        out.contains("textDocument/publishDiagnostics"),
        "no diagnostics: {out}"
    );
    assert!(
        out.contains("pasls.inactiveRegions"),
        "no inactiveRegions: {out}"
    );
}

#[test]
fn did_open_clean_source_publishes_empty_diagnostics() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {
                "uri": "file:///tmp/clean.pas",
                "languageId": "pascal",
                "version": 1,
                "text": "program Clean;\nbegin\nend.\n"
            }
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(
        out.contains("\"diagnostics\":[]"),
        "expected empty diagnostics: {out}"
    );
}

#[test]
fn method_jsonfile_pairs_are_replayed_before_loop() {
    let init = json!({"capabilities": {}});
    let mut output = Vec::new();
    handlers::run(
        &frame(&json!({"jsonrpc": "2.0", "method": "exit"}))[..],
        &mut output,
        &[("initialize".to_string(), init)],
    )
    .unwrap();
    let out = String::from_utf8(output).unwrap();
    assert!(
        out.contains("\"id\":null") || out.contains("textDocumentSync"),
        "{out}"
    );
}
