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
    session_full(
        extra,
        initialization_options,
        SRC,
        "file:///tmp/project/demo.pas",
        "file:///tmp/project",
    )
}

fn session_full(
    extra: &[Value],
    initialization_options: Option<Value>,
    src: &str,
    uri: &str,
    root: &str,
) -> String {
    let mut msgs = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": root,
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}},
            "initializationOptions": initialization_options.unwrap_or(json!({}))
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": uri, "languageId": "pascal", "version": 1, "text": src}
        }}),
    ];
    msgs.extend(extra.iter().cloned());
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    run_session(&msgs)
}

fn goto_request(id: i64, method: &str, line: u32, character: u32) -> Value {
    goto_request_at(id, method, "file:///tmp/project/demo.pas", line, character)
}

fn goto_request_at(id: i64, method: &str, uri: &str, line: u32, character: u32) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {
        "textDocument": {"uri": uri},
        "position": {"line": line, "character": character}
    }})
}

fn hover_request(id: i64, uri: &str, line: u32, character: u32) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": {
        "textDocument": {"uri": uri},
        "position": {"line": line, "character": character}
    }})
}

fn hover_value(out: &str, id: i64) -> String {
    let msgs = frames(out);
    response(&msgs, id)["result"]["contents"]["value"]
        .as_str()
        .unwrap()
        .to_string()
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
    assert!(value.contains("Does it."), "{value}");
    // Docs hint also carries the source file (relative to the workspace root).
    assert!(value.contains("Source: demo.pas"), "{value}");
}

// Lines (0-based):
// 0 program Hints;
// 1 type
// 2   TColor = (clRed, clGreen);
// 3 const
// 4   MaxCount: Integer = 42;
// 5 var
// 6   Counter, Total: Integer = 0;
// 7   Paint: TColor;
// 8 begin
// 9   Counter := MaxCount;
// 10   Paint := clRed;
// 11 end.
const HINTS_SRC: &str = "program Hints;\ntype\n  TColor = (clRed, clGreen);\nconst\n  MaxCount: Integer = 42;\nvar\n  Counter, Total: Integer = 0;\n  Paint: TColor;\nbegin\n  Counter := MaxCount;\n  Paint := clRed;\nend.\n";

const HINTS_URI: &str = "file:///tmp/project/hints.pas";

fn hints_session(requests: &[Value]) -> String {
    session_full(requests, None, HINTS_SRC, HINTS_URI, "file:///tmp/project")
}

#[test]
fn hover_var_with_initializer_shows_var_signature() {
    // Counter on line 9 (`  Counter := MaxCount;`), columns 2..9.
    let out = hints_session(&[hover_request(2, HINTS_URI, 9, 4)]);
    let value = hover_value(&out, 2);
    assert!(
        value.contains("```pascal\nvar Counter, Total: Integer = 0;\n```"),
        "{value}"
    );
}

#[test]
fn hover_static_var_shows_full_declaration_and_source_file() {
    let src = "program P;\nvar\n  static shared: Int128 = 0;\nbegin\n  shared := 1;\nend.\n";
    let uri = "file:///tmp/project/p.pas";
    // `shared` in the body (line 4, char 2).
    let out = session_full(
        &[hover_request(2, uri, 4, 2)],
        None,
        src,
        uri,
        "file:///tmp/project",
    );
    let value = hover_value(&out, 2);
    assert!(
        value.contains("```pascal\nstatic shared: Int128 = 0;\n```"),
        "{value}"
    );
    // The docs hint carries the source file (relative to the root).
    assert!(value.contains("Source: p.pas"), "{value}");
}

#[test]
fn hover_on_proc_param_shows_param_type() {
    let src = "program P;\nfunction Multiply(A, B: Integer): Integer;\nbegin\n  Result := A * B;\nend;\nbegin\nend.\n";
    let uri = "file:///tmp/project/p.pas";
    // A in the signature (line 1, char 18) and A in the body (line 3, char 12).
    let out = session_full(
        &[hover_request(2, uri, 1, 18), hover_request(3, uri, 3, 12)],
        None,
        src,
        uri,
        "file:///tmp/project",
    );
    for id in [2, 3] {
        let value = hover_value(&out, id);
        assert!(
            value.contains("```pascal\nA: Integer\n```"),
            "id {id}: {value}"
        );
    }
}

#[test]
fn hover_const_shows_const_signature() {
    // MaxCount on line 9, columns 13..21.
    let out = hints_session(&[hover_request(2, HINTS_URI, 9, 15)]);
    let value = hover_value(&out, 2);
    assert!(
        value.contains("```pascal\nconst MaxCount: Integer = 42;\n```"),
        "{value}"
    );
}

#[test]
fn hover_type_alias_shows_type_signature() {
    // TColor on line 7 (`  Paint: TColor;`), columns 9..15.
    let out = hints_session(&[hover_request(2, HINTS_URI, 7, 11)]);
    let value = hover_value(&out, 2);
    assert!(
        value.contains("```pascal\ntype TColor = (clRed, clGreen);\n```"),
        "{value}"
    );
}

const HINTS_DEMO: &str = include_str!("fixtures/hints/hints-demo.pas");

#[test]
fn hover_uses_hints_fixture_unit_declarations() {
    // Open hints-demo.pas with the hints fixture dir as workspace root so
    // hints_fpc.pp is scanned from disk for cross-file resolution.
    let root = format!("file://{}/tests/fixtures/hints", env!("CARGO_MANIFEST_DIR"));
    let uri = format!("{root}/hints-demo.pas");
    let out = session_full(
        &[
            // CVarExport in `WriteLn(CVarExport);` on line 18, columns 10..20.
            hover_request(2, &uri, 18, 12),
            // CdeclProc(1) on line 9, columns 2..11.
            hover_request(3, &uri, 9, 4),
        ],
        None,
        HINTS_DEMO,
        &uri,
        &root,
    );
    // var section of hints_fpc.pp: `var` keyword + raw declarator slice.
    let var_value = hover_value(&out, 2);
    assert!(
        var_value.contains("var CVarExport: Integer; cvar;"),
        "{var_value}"
    );
    // Procedures keep the raw declaration slice.
    let proc_value = hover_value(&out, 3);
    assert!(
        proc_value.contains("procedure CdeclProc(X: Integer); cdecl;"),
        "{proc_value}"
    );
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
    // Method kind (CompletionItemKind.Method = 2); detail is name/container
    // only — the source file lives in the hover docs hint.
    assert_eq!(doit["kind"], json!(2));
    assert_eq!(doit["detail"], json!("TThing.DoIt"));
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

// --- Phase C: definition into a "system-like" unit living only on a search
// path (fake RTL dir in a temp dir, injected via -Fu; the workspace holds
// only the tests/fixtures/units pair).

/// Fake `SysUtils` unit: declares TInterfacedObject, consumed by
/// program-consumer.pas but present only under the fake rtl dir.
// Lines (0-based):
// 0 unit SysUtils;
// 1 interface
// 2 type
// 3   TInterfacedObject = class(TObject)
// 4   end;
// 5 implementation
// 6 end.
const FAKE_SYSUTILS: &str = "unit SysUtils;\ninterface\ntype\n  TInterfacedObject = class(TObject)\n  end;\nimplementation\nend.\n";

struct RtlFixture {
    rtl_dir: std::path::PathBuf,
    sysutils_uri: String,
}

fn rtl_fixture(tag: &str) -> RtlFixture {
    let dir = std::env::temp_dir().join(format!("pascaloxide-rtl-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rtl = dir.join("rtl");
    std::fs::create_dir_all(&rtl).unwrap();
    std::fs::write(rtl.join("sysutils.pp"), FAKE_SYSUTILS).unwrap();
    let sysutils_uri = format!("file://{}", rtl.join("sysutils.pp").display());
    RtlFixture {
        rtl_dir: rtl,
        sysutils_uri,
    }
}

impl Drop for RtlFixture {
    fn drop(&mut self) {
        if let Some(parent) = self.rtl_dir.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}

const CONSUMER_SRC: &str = include_str!("fixtures/units/program-consumer.pas");

#[test]
fn definition_into_search_path_only_unit() {
    let rtl = rtl_fixture("nav");
    let root = format!("file://{}/tests/fixtures/units", env!("CARGO_MANIFEST_DIR"));
    let uri = format!("{root}/program-consumer.pas");
    // -Fu<fake rtl> puts SysUtils on the unit search path; it never appears
    // under the workspace root, so only the UnitCache-based scan can find it.
    let options = json!({"fpcOptions": [format!("-Fu{}", rtl.rtl_dir.display())]});
    // TInterfacedObject in `class(TInterfacedObject, ILogger)` on line 13.
    let out = session_full(
        &[goto_request_at(2, "textDocument/definition", &uri, 13, 30)],
        Some(options),
        CONSUMER_SRC,
        &uri,
        &root,
    );
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["uri"], json!(rtl.sysutils_uri), "{result}");
    // The interface declaration of TInterfacedObject is on line 3 of the
    // fake sysutils.pp.
    assert_eq!(result["range"]["start"]["line"], json!(3), "{result}");
}

#[test]
fn hover_into_search_path_only_unit() {
    let rtl = rtl_fixture("hover");
    let root = format!("file://{}/tests/fixtures/units", env!("CARGO_MANIFEST_DIR"));
    let uri = format!("{root}/program-consumer.pas");
    let options = json!({"fpcOptions": [format!("-Fu{}", rtl.rtl_dir.display())]});
    let out = session_full(
        &[hover_request(2, &uri, 13, 30)],
        Some(options),
        CONSUMER_SRC,
        &uri,
        &root,
    );
    let value = hover_value(&out, 2);
    assert!(value.contains("TInterfacedObject"), "{value}");
}
