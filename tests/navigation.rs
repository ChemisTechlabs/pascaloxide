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

const SRC: &str = "unit Demo;\ninterface\ntype\n  TThing = class\n    procedure DoIt;\n  end;\nimplementation\nprocedure TThing.DoIt;\nbegin\n  DoIt;\nend;\nend.\n";

fn session(extra: &[Value]) -> String {
    let mut msgs = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas", "languageId": "pascal", "version": 1, "text": SRC}
        }}),
    ];
    msgs.extend(extra.iter().cloned());
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    run_session(&msgs)
}

#[test]
fn definition_finds_declaration() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/definition", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 9, "character": 4}
        }}),
    ]);
    assert!(out.contains("\"id\":2"), "{out}");
    assert!(out.contains("demo.pas"), "{out}");
}

#[test]
fn hover_returns_markdown_block() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/hover", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 9, "character": 4}
        }}),
    ]);
    assert!(out.contains("```pascal"), "{out}");
    assert!(out.contains("DoIt"), "{out}");
}

#[test]
fn completion_suggests_identifiers_with_prefix() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 9, "character": 5}
        }}),
    ]);
    assert!(out.contains("DoIt"), "{out}");
    assert!(out.contains("isIncomplete"), "{out}");
}

#[test]
fn references_finds_all_occurrences() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/references", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 9, "character": 4},
            "context": {"includeDeclaration": true}
        }}),
    ]);
    assert!(out.contains("\"id\":2"), "{out}");
    assert!(out.matches("\"range\"").count() >= 2, "{out}");
}

#[test]
fn rename_produces_per_file_edits() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/rename", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 9, "character": 4},
            "newName": "RunIt"
        }}),
    ]);
    assert!(out.contains("RunIt"), "{out}");
    assert!(out.contains("demo.pas"), "{out}");
}

#[test]
fn prepare_rename_returns_range_and_placeholder() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/prepareRename", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 9, "character": 4}
        }}),
    ]);
    assert!(out.contains("placeholder"), "{out}");
    assert!(out.contains("DoIt"), "{out}");
}

#[test]
fn execute_command_invert_assignment() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "workspace/executeCommand", "params": {
            "command": "pascaloxide.invertAssignment",
            "arguments": ["file:///tmp/project/demo.pas", {"line": 9, "character": 2}, {"line": 9, "character": 8}]
        }}),
    ]);
    assert!(out.contains("\"id\":2"), "{out}");
}

#[test]
fn execute_command_format_code_returns_whole_file_edit() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "workspace/executeCommand", "params": {
            "command": "pasls.formatCode",
            "arguments": ["file:///tmp/project/demo.pas", ""]
        }}),
    ]);
    assert!(
        out.contains("4294967295"),
        "whole-file replace range expected: {out}"
    );
}

#[test]
fn unknown_command_is_invalid_params() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "workspace/executeCommand", "params": {
            "command": "pasls.nope", "arguments": []
        }}),
    ]);
    assert!(out.contains("-32602"), "{out}");
}
