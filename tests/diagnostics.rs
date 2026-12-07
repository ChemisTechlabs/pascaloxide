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
            msg.starts_with("broken.pas(") && msg.contains(") : "),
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
fn did_change_republishes_diagnostics() {
    // Phase B (deliberate deviation from the pasls quirk where the didChange
    // check is commented out): initialize -> didOpen -> didChange-with-error
    // publishes twice — once on open, once on change.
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
    assert_eq!(diags.len(), 2, "open + change publish: {out:?}");
    assert_eq!(diags[0]["params"]["diagnostics"], json!([]), "clean open");
    let arr = diags[1]["params"]["diagnostics"].as_array().unwrap();
    assert!(!arr.is_empty(), "didChange republishes the new error");
    assert!(
        arr.iter().any(|d| d["severity"] == 1 && d["code"] == 1),
        "error diagnostic on change: {arr:?}"
    );
    assert_eq!(diags[1]["params"]["version"], json!(2));
}

// `uses Foo, Bar;` is line 1; `Foo` spans characters 5..8, `Bar` 10..13.
// `Bar.Baz;` in the body uses Bar, so only Foo is unused.
const UNUSED_UNIT: &str = "program P;\nuses Foo, Bar;\nbegin\n  Bar.Baz;\nend.\n";
const ALL_USED: &str = "program P;\nuses Bar;\nbegin\n  Bar.Baz;\nend.\n";

#[test]
fn unused_unit_in_uses_clause_publishes_warning_with_severity_2() {
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/uses.pas", UNUSED_UNIT));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(diags.len(), 1, "one publish on open: {out:?}");
    let arr = diags[0]["params"]["diagnostics"].as_array().unwrap();
    let warnings: Vec<&Value> = arr.iter().filter(|d| d["severity"] == 2).collect();
    assert_eq!(warnings.len(), 1, "exactly one warning, for Foo: {arr:?}");
    assert_eq!(warnings[0]["code"], 2, "code always 2 for warnings");
    let msg = warnings[0]["message"].as_str().unwrap();
    assert!(
        msg.starts_with("uses.pas(") && msg.contains(") : ") && msg.contains("Foo"),
        "message format <file>(line,col) : msg, got: {msg}"
    );
    let range = &warnings[0]["range"];
    assert_eq!(range["start"]["line"], json!(1));
    assert_eq!(range["start"]["character"], json!(5));
    assert_eq!(range["end"]["character"], json!(8));
    // Bar is referenced in the body -> no warning for it, no errors either.
    assert!(
        !arr.iter()
            .any(|d| d["message"].as_str().unwrap().contains("Bar")),
        "used unit must not warn: {arr:?}"
    );
    assert!(arr.iter().all(|d| d["severity"] == 2), "{arr:?}");
}

#[test]
fn used_unit_in_uses_clause_publishes_no_warning() {
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/used.pas", ALL_USED));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0]["params"]["diagnostics"], json!([]), "{out:?}");
}

#[test]
fn message_path_is_relative_to_root_but_absolute_outside_it() {
    let mut msgs = init_msgs(None);
    // Inside the workspace root -> relative, cargo-style.
    msgs.push(did_open("file:///tmp/project/sub/inner.pas", UNUSED_UNIT));
    // Outside the workspace root -> absolute path kept.
    msgs.push(did_open("file:///elsewhere/outside.pas", UNUSED_UNIT));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    let mut msgs: Vec<&str> = diags
        .iter()
        .flat_map(|d| {
            d["params"]["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["message"].as_str().unwrap())
        })
        .collect();
    msgs.sort();
    assert!(
        msgs.iter().any(|m| m.starts_with("sub/inner.pas(")),
        "under root must be relative: {msgs:?}"
    );
    assert!(
        msgs.iter()
            .any(|m| m.starts_with("/elsewhere/outside.pas(")),
        "outside root must stay absolute: {msgs:?}"
    );
}

#[test]
fn initialize_advertises_open_close_full_change_and_save() {
    let mut msgs = init_msgs(None);
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let resp = out
        .iter()
        .find(|m| m.get("method").is_none() && m["id"] == json!(1))
        .expect("initialize response");
    let sync = &resp["result"]["capabilities"]["textDocumentSync"];
    assert_eq!(sync["openClose"], json!(true), "openClose advertised");
    assert_eq!(sync["change"], json!(1), "change stays Full (locked)");
    assert_eq!(sync["save"], json!(true), "save advertised");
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

#[test]
fn undeclared_identifier_publishes_warning_code_3() {
    // `Ghost` is used but never declared; `Ok`, the program name and builtin
    // types must not warn.
    let src = "program P;\nvar Ok: Integer;\nbegin\n  Ok := 1;\n  Ghost := 2;\nend.\n";
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/p.pas", src));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    assert_eq!(diags.len(), 1, "{out:?}");
    let arr = diags[0]["params"]["diagnostics"].as_array().unwrap();
    let undeclared: Vec<&Value> = arr.iter().filter(|d| d["code"] == json!(3)).collect();
    assert_eq!(undeclared.len(), 1, "exactly one code-3 warning: {arr:?}");
    assert_eq!(undeclared[0]["severity"], json!(2));
    let msg = undeclared[0]["message"].as_str().unwrap();
    assert!(
        msg == "p.pas(4,2) : Identifier \"Ghost\" is not declared",
        "got: {msg}"
    );
    assert_eq!(undeclared[0]["range"]["start"]["line"], json!(4));
    assert_eq!(undeclared[0]["range"]["start"]["character"], json!(2));
}

#[test]
fn member_access_and_declarations_are_not_undeclared() {
    // Bar is declared; `Baz` after the dot is a member, not a global use.
    let src = "program P;\nvar Bar: TBar;\nbegin\n  Bar.Baz := 1;\nend.\n";
    // TBar itself is undeclared here, so expect exactly that one warning and
    // no warning for Bar/Baz.
    let mut msgs = init_msgs(None);
    msgs.push(did_open("file:///tmp/project/m.pas", src));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    let arr = diags[0]["params"]["diagnostics"].as_array().unwrap();
    let code3: Vec<&Value> = arr.iter().filter(|d| d["code"] == json!(3)).collect();
    assert_eq!(code3.len(), 1, "only TBar: {arr:?}");
    assert!(
        code3[0]["message"].as_str().unwrap().contains("TBar"),
        "{arr:?}"
    );
}

#[test]
fn identifier_exported_by_used_unit_is_not_flagged() {
    let src = "program C;\nuses unit_geometry;\nvar X: Double;\nbegin\n  X := Distance;\nend.\n";
    let mut msgs = init_msgs(Some(json!({"fpcOptions": ["-Futests/fixtures/units"]})));
    msgs.push(did_open("file:///tmp/project/consumer.pas", src));
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    let out = frames(&run_session(&msgs));
    let diags = diagnostics_notifications(&out);
    let arr = diags[0]["params"]["diagnostics"].as_array().unwrap();
    let code3: Vec<&Value> = arr.iter().filter(|d| d["code"] == json!(3)).collect();
    assert!(
        code3.is_empty(),
        "Distance comes from unit_geometry: {arr:?}"
    );
}
