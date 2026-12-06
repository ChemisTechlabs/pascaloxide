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

/// initialize + initialized + didOpen(`doc_uri`, `text`) + `extra` + exit.
fn session_with_doc(doc_uri: &str, text: &str, extra: &[Value]) -> String {
    let mut msgs = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": doc_uri, "languageId": "pascal", "version": 1, "text": text}
        }}),
    ];
    msgs.extend(extra.iter().cloned());
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    run_session(&msgs)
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

// `  Show('hi', 2);` is line 5, `  Show('a', 1, 2, 3);` is line 6.
const SIG_SRC: &str = "program Demo;\nprocedure Show(const Msg: string; Count: Integer);\nbegin\nend;\nbegin\n  Show('hi', 2);\n  Show('a', 1, 2, 3);\nend.\n";

#[test]
fn signature_help_on_call_position_returns_signatures() {
    // Cursor right after the comma in `Show('hi', |2)`: one top-level comma
    // before the cursor, so ParameterIndex = 1 and activeParameter = 0.
    let out = session_with_doc(
        "file:///tmp/sig.pas",
        SIG_SRC,
        &[
            json!({"jsonrpc": "2.0", "id": 3, "method": "textDocument/signatureHelp", "params": {
                "textDocument": {"uri": "file:///tmp/sig.pas"},
                "position": {"line": 5, "character": 12}
            }}),
        ],
    );
    let msgs = frames(&out);
    let resp = response(&msgs, 3);
    let result = &resp["result"];
    assert!(resp.get("error").is_none(), "unexpected error: {resp}");
    let signatures = result["signatures"].as_array().expect("signatures");
    assert_eq!(signatures.len(), 1, "one signature expected: {result}");
    assert!(
        signatures[0]["label"].as_str().unwrap().contains("Show"),
        "{}",
        signatures[0]
    );
    assert_eq!(signatures[0]["parameters"].as_array().unwrap().len(), 2);
    assert_eq!(result["activeSignature"], json!(0));
    assert_eq!(result["activeParameter"], json!(0), "{result}");
}

#[test]
fn signature_help_active_parameter_is_unclamped() {
    // Cursor after the third comma in `Show('a', 1, 2, |3)`: ParameterIndex
    // = 3, activeParameter = 2 even though the declaration has only 2
    // parameters (PLAN.md §6.4: unclamped).
    let out = session_with_doc(
        "file:///tmp/sig.pas",
        SIG_SRC,
        &[
            json!({"jsonrpc": "2.0", "id": 3, "method": "textDocument/signatureHelp", "params": {
                "textDocument": {"uri": "file:///tmp/sig.pas"},
                "position": {"line": 6, "character": 17}
            }}),
        ],
    );
    let msgs = frames(&out);
    let result = &response(&msgs, 3)["result"];
    assert_eq!(
        result["signatures"][0]["parameters"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(result["activeParameter"], json!(2), "{result}");
}

#[test]
fn signature_help_without_enclosing_call_returns_null() {
    let out = session_with_doc(
        "file:///tmp/sig.pas",
        SIG_SRC,
        &[
            json!({"jsonrpc": "2.0", "id": 3, "method": "textDocument/signatureHelp", "params": {
                "textDocument": {"uri": "file:///tmp/sig.pas"},
                "position": {"line": 0, "character": 3}
            }}),
        ],
    );
    let msgs = frames(&out);
    let resp = response(&msgs, 3);
    assert!(resp.get("error").is_none(), "unexpected error: {resp}");
    assert!(resp["result"].is_null(), "expected null result: {resp}");
}

#[test]
fn code_action_returns_null() {
    let out = session_with_doc(
        "file:///tmp/sig.pas",
        SIG_SRC,
        &[
            json!({"jsonrpc": "2.0", "id": 3, "method": "textDocument/codeAction", "params": {
                "textDocument": {"uri": "file:///tmp/sig.pas"},
                "range": {"start": {"line": 5, "character": 2}, "end": {"line": 5, "character": 15}},
                "context": {"diagnostics": []}
            }}),
        ],
    );
    let msgs = frames(&out);
    let resp = response(&msgs, 3);
    assert!(resp.get("error").is_none(), "unexpected error: {resp}");
    assert!(
        resp["result"].is_null(),
        "codeAction stub must be null: {resp}"
    );
}

#[test]
fn inlay_hint_returns_empty_list() {
    let out = session_with_doc(
        "file:///tmp/sig.pas",
        SIG_SRC,
        &[
            json!({"jsonrpc": "2.0", "id": 3, "method": "textDocument/inlayHint", "params": {
                "textDocument": {"uri": "file:///tmp/sig.pas"},
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 7, "character": 4}}
            }}),
        ],
    );
    let msgs = frames(&out);
    let resp = response(&msgs, 3);
    assert!(resp.get("error").is_none(), "unexpected error: {resp}");
    assert_eq!(
        resp["result"],
        json!([]),
        "inlayHint stub must be []: {resp}"
    );
}

// `  A := B;` is line 2 of CMD_SRC; range (2,2)-(2,8) selects `A := B`.
const CMD_SRC: &str = "program P;\nbegin\n  A := B;\nend.\n";

#[test]
fn execute_command_sends_apply_edit_request_and_returns_null() {
    let uri = "file:///tmp/cmd.pas";
    let out = session_with_doc(
        uri,
        CMD_SRC,
        &[
            json!({"jsonrpc": "2.0", "id": 5, "method": "workspace/executeCommand", "params": {
                "command": "pasls.invertAssignment",
                "arguments": [uri, {"line": 2, "character": 2}, {"line": 2, "character": 8}]
            }}),
        ],
    );
    let msgs = frames(&out);
    // The command response has a null result (the edit goes via applyEdit).
    let resp = response(&msgs, 5);
    assert!(resp.get("error").is_none(), "unexpected error: {resp}");
    assert!(
        resp["result"].is_null(),
        "executeCommand must return null: {resp}"
    );
    // A workspace/applyEdit REQUEST went out first, with a string id
    // starting '_' and the command name as label.
    let apply = msgs
        .iter()
        .find(|m| m["method"] == "workspace/applyEdit")
        .expect("workspace/applyEdit request missing");
    let id = apply["id"].as_str().expect("string id");
    assert!(id.starts_with('_'), "id must start with '_': {id}");
    assert_eq!(apply["params"]["label"], json!("pasls.invertAssignment"));
    let edit = &apply["params"]["edit"]["documentChanges"][0];
    assert_eq!(edit["textDocument"]["uri"], json!(uri));
    assert_eq!(edit["edits"][0]["newText"], json!("B := A"), "{apply}");
    assert_eq!(
        edit["edits"][0]["range"],
        json!({"start": {"line": 2, "character": 2}, "end": {"line": 2, "character": 8}})
    );
}

#[test]
fn apply_edit_document_version_is_null_for_sublime_and_zero_otherwise() {
    for (client, expect_null) in [("Sublime Text LSP", true), ("Some Other Client", false)] {
        let uri = "file:///tmp/cmd.pas";
        let msgs_in = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "rootUri": "file:///tmp/project",
                "clientInfo": {"name": client},
                "capabilities": {}
            }}),
            json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
            json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
                "textDocument": {"uri": uri, "languageId": "pascal", "version": 1, "text": CMD_SRC}
            }}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "workspace/executeCommand", "params": {
                "command": "pasls.formatCode",
                "arguments": [uri, ""]
            }}),
            json!({"jsonrpc": "2.0", "method": "exit"}),
        ];
        let out = run_session(&msgs_in);
        let frames = frames(&out);
        let apply = frames
            .iter()
            .find(|m| m["method"] == "workspace/applyEdit")
            .unwrap_or_else(|| panic!("applyEdit missing for {client}: {out}"));
        let version = &apply["params"]["edit"]["documentChanges"][0]["textDocument"]["version"];
        if expect_null {
            assert!(
                version.is_null(),
                "{client}: expected null version: {apply}"
            );
        } else {
            assert_eq!(*version, json!(0), "{client}: expected version 0: {apply}");
        }
    }
}
