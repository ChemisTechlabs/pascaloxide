//! Port of the testlsp Diagnostic suite per PLAN.md phase 9 / §6.2.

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
        msgs.push(serde_json::from_slice(&bytes[body_start..body_start + len]).unwrap());
        pos = body_start + len;
    }
    msgs
}

fn init_msgs(init_options: Option<Value>) -> Vec<Value> {
    let mut params = json!({
        "rootUri": "file:///tmp/project",
        "capabilities": {}
    });
    if let Some(opts) = init_options {
        params["initializationOptions"] = opts;
    }
    vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
    ]
}

fn did_open(uri: &str, text: &str) -> Value {
    json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
        "textDocument": {"uri": uri, "languageId": "pascal", "version": 1, "text": text}
    }})
}

fn diagnostics_notifications(msgs: &[Value]) -> Vec<&Value> {
    msgs.iter()
        .filter(|m| m["method"] == "textDocument/publishDiagnostics")
        .collect()
}

const BROKEN: &str = "program Broken;\nbegin\n  x := ;\nend.\n";
const CLEAN: &str = "program Ok;\nbegin\nend.\n";

#[test]
fn broken_source_publishes_error_diagnostics_with_code_1() {
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/broken.pas", BROKEN));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(diags.len(), 1, "expected one publishDiagnostics: {out:?}");
    let params = &diags[0]["params"];
    assert_eq!(params["uri"], "file:///tmp/project/broken.pas");
    let arr = params["diagnostics"].as_array().unwrap();
    assert!(!arr.is_empty());
    for d in arr {
        assert_eq!(d["severity"], 1, "severity always Error (§6.2)");
        assert_eq!(d["code"], 1, "code always 1");
        let msg = d["message"].as_str().unwrap();
        assert!(
            msg.starts_with("/tmp/project/broken.pas(") && msg.contains(") : "),
            "message format <file>(line,col) : msg, got: {msg}"
        );
        // 0-based range
        let start = &d["range"]["start"];
        assert!(start["line"].as_u64().unwrap() < 10);
    }
}

#[test]
fn clean_source_publishes_empty_diagnostics() {
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/ok.pas", CLEAN));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0]["params"]["diagnostics"], json!([]));
}

#[test]
fn did_close_clears_diagnostics() {
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/broken.pas", BROKEN));
    msgs.push(
        json!({"jsonrpc": "2.0", "method": "textDocument/didClose", "params": {
            "textDocument": {"uri": "file:///tmp/project/broken.pas"}
        }}),
    );
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(diags.len(), 2, "open publishes, close clears: {out:?}");
    assert_eq!(diags[1]["params"]["diagnostics"], json!([]));
}

#[test]
fn did_change_does_not_republish_diagnostics() {
    // §6.2: the didChange check is commented out in pasls — diagnostics
    // refresh on open/save only, not per keystroke.
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/ok.pas", CLEAN));
    msgs.push(
        json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
            "textDocument": {"uri": "file:///tmp/project/ok.pas", "version": 2},
            "contentChanges": [{"text": BROKEN}]
        }}),
    );
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(
        diags.len(),
        1,
        "didChange must not publish diagnostics: {out:?}"
    );
}

#[test]
fn show_syntax_errors_sends_error_show_message_with_warning_prefix() {
    let mut msgs = init_msgs(Some(json!({"showSyntaxErrors": true})));
    msgs.push(did_open("file:///tmp/project/broken.pas", BROKEN));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let shows = out
        .iter()
        .filter(|m| m["method"] == "window/showMessage")
        .collect::<Vec<_>>();
    assert_eq!(shows.len(), 1, "expected one showMessage: {out:?}");
    assert_eq!(
        shows[0]["params"]["type"], 1,
        "pasls sends Error, not warning"
    );
    let msg = shows[0]["params"]["message"].as_str().unwrap();
    assert!(
        msg.starts_with('\u{26a0}'),
        "prefix is the warning sign: {msg}"
    );
}

#[test]
fn check_syntax_false_disables_diagnostics() {
    let mut msgs = init_msgs(Some(json!({"checkSyntax": false})));
    msgs.push(did_open("file:///tmp/project/broken.pas", BROKEN));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    assert!(
        diagnostics_notifications(&out).is_empty(),
        "no diagnostics when checkSyntax=false: {out:?}"
    );
}
