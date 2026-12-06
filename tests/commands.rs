use lsp_types::Uri;
use pascaloxide::features::commands;
use pascaloxide::lsp::transport::Transport;
use pascaloxide::server::context::{Document, ServerContext};
use serde_json::{Value, json};

/// Parse a Transport output stream back into JSON-RPC messages.
fn frames(out: &[u8]) -> Vec<Value> {
    let mut msgs = Vec::new();
    let mut pos = 0usize;
    while pos < out.len() {
        let rel = out[pos..]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("header terminator");
        let header = std::str::from_utf8(&out[pos..pos + rel]).unwrap();
        let len = header
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .and_then(|v| v.trim().parse::<usize>().ok())
            })
            .expect("content-length header");
        let body_start = pos + rel + 4;
        msgs.push(serde_json::from_slice(&out[body_start..body_start + len]).unwrap());
        pos = body_start + len;
    }
    msgs
}

fn ctx_with_doc(uri: &str, text: &str) -> ServerContext {
    let mut ctx = ServerContext::default();
    let uri: Uri = uri.parse().unwrap();
    let mut doc = Document {
        uri: uri.clone(),
        language_id: "pascal".to_string(),
        version: 1,
        text: text.to_string(),
        tree: None,
    };
    doc.reparse();
    ctx.documents.insert(uri, doc);
    ctx
}

/// Run one executeCommand against an in-memory transport; returns the
/// handler result plus the parsed outgoing messages (the applyEdit request).
fn run_command(ctx: &ServerContext, params: Value) -> (Option<Value>, Vec<Value>) {
    let mut out = Vec::new();
    let mut transport = Transport::new(&b""[..], &mut out);
    let result = commands::execute_command(ctx, &mut transport, Some(params)).unwrap();
    (result, frames(&out))
}

fn apply_edit_of(msgs: &[Value]) -> &Value {
    msgs.iter()
        .find(|m| m["method"] == "workspace/applyEdit")
        .expect("workspace/applyEdit request missing")
}

// `  A := B;` is line 2, `  Flag := true;` is line 3 of SRC.
const SRC: &str = "program P;\nbegin\n  A := B;\n  Flag := true;\nend.\n";

#[test]
fn invert_assignment_swaps_colon_equals() {
    let uri = "file:///tmp/cmd.pas";
    let ctx = ctx_with_doc(uri, SRC);
    let (result, msgs) = run_command(
        &ctx,
        json!({"command": "pascaloxide.invertAssignment", "arguments": [
            uri, {"line": 2, "character": 2}, {"line": 2, "character": 8}
        ]}),
    );
    assert!(
        result.is_none(),
        "executeCommand must return null: {result:?}"
    );
    let apply = apply_edit_of(&msgs);
    assert!(apply["id"].as_str().unwrap().starts_with('_'));
    assert_eq!(
        apply["params"]["label"],
        json!("pascaloxide.invertAssignment")
    );
    let edit = &apply["params"]["edit"]["documentChanges"][0];
    assert_eq!(edit["edits"][0]["newText"], json!("B := A"));
    assert_eq!(
        edit["edits"][0]["range"],
        json!({"start": {"line": 2, "character": 2}, "end": {"line": 2, "character": 8}})
    );
}

#[test]
fn invert_assignment_flips_boolean_literals() {
    let uri = "file:///tmp/cmd.pas";
    let ctx = ctx_with_doc(uri, SRC);
    // Range (3,10)-(3,14) selects `true` in `  Flag := true;`.
    let (result, msgs) = run_command(
        &ctx,
        json!({"command": "pasls.invertAssignment", "arguments": [
            uri, {"line": 3, "character": 10}, {"line": 3, "character": 14}
        ]}),
    );
    assert!(result.is_none());
    let edit = &apply_edit_of(&msgs)["params"]["edit"]["documentChanges"][0];
    assert_eq!(edit["edits"][0]["newText"], json!("false"));
}

#[test]
fn remove_unused_units_strips_units_not_used_in_the_body() {
    let uri = "file:///tmp/units.pas";
    let text = "unit Demo;\ninterface\nuses SysUtils, Classes;\nimplementation\nbegin\n  Classes.Init;\nend.\n";
    let ctx = ctx_with_doc(uri, text);
    let (result, msgs) = run_command(
        &ctx,
        json!({"command": "pasls.removeUnusedUnits", "arguments": [
            uri, {"line": 0, "character": 0}
        ]}),
    );
    assert!(result.is_none());
    let apply = apply_edit_of(&msgs);
    assert_eq!(apply["params"]["label"], json!("pasls.removeUnusedUnits"));
    let new_text = apply["params"]["edit"]["documentChanges"][0]["edits"][0]["newText"]
        .as_str()
        .unwrap();
    assert!(new_text.contains("Classes"), "{new_text}");
    assert!(!new_text.contains("SysUtils"), "{new_text}");
    assert!(new_text.contains("Classes.Init;"), "{new_text}");
}

#[test]
fn format_code_returns_whole_file_edit() {
    let uri = "file:///tmp/fmt.pas";
    let ctx = ctx_with_doc(uri, SRC);
    let (result, msgs) = run_command(
        &ctx,
        json!({"command": "pasls.formatCode", "arguments": [uri, ""]}),
    );
    assert!(result.is_none());
    let edit = &apply_edit_of(&msgs)["params"]["edit"]["documentChanges"][0]["edits"][0];
    // Whole-file replace: (0,0)-(u32::MAX,u32::MAX) per PLAN.md §6.4.
    assert_eq!(
        edit["range"],
        json!({"start": {"line": 0, "character": 0}, "end": {"line": u32::MAX, "character": u32::MAX}})
    );
    assert_eq!(
        edit["newText"].as_str().unwrap(),
        pascaloxide::features::format::minimal_format(SRC)
    );
}

#[test]
fn complete_code_and_remove_empty_methods_send_whole_file_edits() {
    let uri = "file:///tmp/cmd.pas";
    let ctx = ctx_with_doc(uri, SRC);
    for command in ["pasls.completeCode", "pascaloxide.removeEmptyMethods"] {
        let (result, msgs) = run_command(&ctx, json!({"command": command, "arguments": [uri]}));
        assert!(result.is_none());
        let edit = &apply_edit_of(&msgs)["params"]["edit"]["documentChanges"][0]["edits"][0];
        assert_eq!(edit["range"]["end"]["line"], json!(u32::MAX), "{command}");
        assert_eq!(edit["newText"].as_str().unwrap(), SRC, "{command}");
    }
}

#[test]
fn unknown_command_is_invalid_params() {
    let ctx = ctx_with_doc("file:///tmp/cmd.pas", SRC);
    let mut out = Vec::new();
    let mut transport = Transport::new(&b""[..], &mut out);
    let err = commands::execute_command(
        &ctx,
        &mut transport,
        Some(json!({"command": "pasls.nope", "arguments": []})),
    )
    .unwrap_err();
    assert_eq!(err.code, -32602, "{err:?}");
}
