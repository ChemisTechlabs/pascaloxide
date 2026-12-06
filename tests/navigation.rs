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

/// Parse the server's output stream back into JSON-RPC messages.
fn frames(out: &str) -> Vec<Value> {
    let bytes = out.as_bytes();
    let mut msgs = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let rel = bytes[pos..]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("header terminator");
        let header = std::str::from_utf8(&bytes[pos..pos + rel]).unwrap();
        let len = header
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .and_then(|v| v.trim().parse::<usize>().ok())
            })
            .expect("content-length header");
        let body_start = pos + rel + 4;
        let body = &bytes[body_start..body_start + len];
        msgs.push(serde_json::from_slice(body).unwrap());
        pos = body_start + len;
    }
    msgs
}

fn response(msgs: &[Value], id: i64) -> &Value {
    msgs.iter()
        .find(|m| m.get("method").is_none() && m["id"] == json!(id))
        .unwrap_or_else(|| panic!("no response for id {id}: {msgs:?}"))
}

// Lines (0-based):
// 0 unit Demo;
// 1 interface
// 2 type
// 3   TThing = class
// 4     /// Does it.
// 5     procedure DoIt; virtual;
// 6   end;
// 7 implementation
// 8 procedure TThing.DoIt;
// 9 begin
// 10   DoIt;
// 11 end;
// 12 end.
const SRC: &str = "unit Demo;\ninterface\ntype\n  TThing = class\n    /// Does it.\n    procedure DoIt; virtual;\n  end;\nimplementation\nprocedure TThing.DoIt;\nbegin\n  DoIt;\nend;\nend.\n";

fn session(extra: &[Value]) -> String {
    session_with_options(extra, None)
}

fn session_with_options(extra: &[Value], initialization_options: Option<Value>) -> String {
    let mut msgs = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}},
            "initializationOptions": initialization_options.unwrap_or(json!({}))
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

fn goto_request(id: i64, method: &str, line: u32, character: u32) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {
        "textDocument": {"uri": "file:///tmp/project/demo.pas"},
        "position": {"line": line, "character": character}
    }})
}

#[test]
fn definition_finds_interface_declaration() {
    let out = session(&[goto_request(2, "textDocument/definition", 10, 4)]);
    assert!(out.contains("\"id\":2"), "{out}");
    assert!(out.contains("demo.pas"), "{out}");
    // The interface declaration of DoIt is on line 5, not the
    // implementation header on line 8.
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["range"]["start"]["line"], json!(5), "{result}");
}

#[test]
fn declaration_finds_first_declaration() {
    let out = session(&[goto_request(2, "textDocument/declaration", 10, 4)]);
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["range"]["start"]["line"], json!(5), "{result}");
}

#[test]
fn implementation_finds_method_body_header() {
    // From the call site.
    let out = session(&[goto_request(2, "textDocument/implementation", 10, 4)]);
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["range"]["start"]["line"], json!(8), "{result}");
    // From the dotted name in the implementation header itself.
    let out = session(&[goto_request(2, "textDocument/implementation", 8, 18)]);
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["range"]["start"]["line"], json!(8), "{result}");
}

#[test]
fn hover_returns_markdown_block_with_doc_comment() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/hover", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 10, "character": 4}
        }}),
    ]);
    assert!(out.contains("```pascal"), "{out}");
    assert!(out.contains("DoIt"), "{out}");
    // §6.4: smart hint + "\n\n---\n" + doc comments.
    assert!(out.contains("---"), "{out}");
    assert!(out.contains("Does it."), "{out}");
    let msgs = frames(&out);
    let value = response(&msgs, 2)["result"]["contents"]["value"]
        .as_str()
        .unwrap();
    assert!(value.contains("```pascal\n"), "{value}");
    assert!(value.contains("\n\n---\n"), "{value}");
    assert!(value.ends_with("Does it."), "{value}");
}

#[test]
fn completion_suggests_identifiers_with_prefix() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 10, "character": 5}
        }}),
    ]);
    assert!(out.contains("DoIt"), "{out}");
    assert!(out.contains("isIncomplete"), "{out}");
}

#[test]
fn completion_uses_snippet_insert_text() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 10, "character": 5}
        }}),
    ]);
    // insertCompletionsAsSnippets defaults to true: name($0).
    assert!(out.contains("DoIt($0)"), "{out}");
    assert!(out.contains("\"insertTextFormat\":2"), "{out}");
    let msgs = frames(&out);
    let items = response(&msgs, 2)["result"]["items"].as_array().unwrap();
    let doit = items
        .iter()
        .find(|i| i["label"] == json!("DoIt"))
        .expect("DoIt item");
    assert_eq!(doit["insertText"], json!("DoIt($0)"));
    assert_eq!(doit["insertTextFormat"], json!(2));
    // Method kind (CompletionItemKind.Method = 2) with Container.ident detail.
    assert_eq!(doit["kind"], json!(2));
    assert_eq!(doit["detail"], json!("TThing.DoIt (demo.pas)"));
}

#[test]
fn references_finds_all_occurrences() {
    let out = session(&[
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/references", "params": {
            "textDocument": {"uri": "file:///tmp/project/demo.pas"},
            "position": {"line": 10, "character": 4},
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
            "position": {"line": 10, "character": 4},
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
            "position": {"line": 10, "character": 4}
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
            "arguments": ["file:///tmp/project/demo.pas", {"line": 10, "character": 2}, {"line": 10, "character": 6}]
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
