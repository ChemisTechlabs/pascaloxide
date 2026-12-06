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

const FOO: &str = include_str!("fixtures/foo.pas");

#[test]
fn document_symbol_returns_nested_symbols_for_capable_client() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": "file:///tmp/project/foo.pas", "languageId": "pascal", "version": 1, "text": FOO}
        }}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/documentSymbol", "params": {
            "textDocument": {"uri": "file:///tmp/project/foo.pas"}
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(out.contains("TForm1"), "class symbol missing: {out}");
    assert!(
        out.contains("\"kind\":12"),
        "SymbolKind.Class=12 expected: {out}"
    );
    assert!(out.contains("Write"), "procedure symbol missing: {out}");
}

#[test]
fn document_symbol_flat_when_client_lacks_hierarchical_support() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": "file:///tmp/project/foo.pas", "languageId": "pascal", "version": 1, "text": FOO}
        }}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/documentSymbol", "params": {
            "textDocument": {"uri": "file:///tmp/project/foo.pas"}
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(
        out.contains("\"location\""),
        "flat SymbolInformation expected: {out}"
    );
    assert!(out.contains("TForm1"), "{out}");
}

#[test]
fn workspace_symbol_scans_workspace_folder() {
    let dir = std::env::temp_dir().join(format!("pascaloxide-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("unit1.pas"), FOO).unwrap();
    let root = format!("file://{}", dir.to_str().unwrap());
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": root,
            "capabilities": {}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "workspace/symbol", "params": {"query": "form"}}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(out.contains("TForm1"), "workspace symbol missing: {out}");
}
