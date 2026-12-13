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
//  0 unit Comp;
//  1 interface
//  2 uses SysUtils;
//  3 type
//  4   TColor = (clRed, clGreen);
//  5   TThing = class
//  6     procedure DoIt;
//  7     property Count: integer read GetCount;
//  8   end;
//  9   TRec = record
// 10     F: integer;
// 11   end;
// 12 const
// 13   MaxN = 10;
// 14 var
// 15   G: integer;
// 16 procedure FreeProc;
// 17 implementation
// 18 procedure FreeProc;
// 19 begin
// 20   (empty line: completion position with empty prefix)
// 21 end;
// 22 end.
const SRC: &str = "unit Comp;\ninterface\nuses SysUtils;\ntype\n  TColor = (clRed, clGreen);\n  TThing = class\n    procedure DoIt;\n    property Count: integer read GetCount;\n  end;\n  TRec = record\n    F: integer;\n  end;\nconst\n  MaxN = 10;\nvar\n  G: integer;\nprocedure FreeProc;\nimplementation\nprocedure FreeProc;\nbegin\n\nend;\nend.\n";

fn completion_session(initialization_options: Value, line: u32, character: u32) -> Vec<Value> {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {},
            "initializationOptions": initialization_options
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": "file:///tmp/project/comp.pas", "languageId": "pascal", "version": 1, "text": SRC}
        }}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {
            "textDocument": {"uri": "file:///tmp/project/comp.pas"},
            "position": {"line": line, "character": character}
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    frames(&out)
}

fn items_of(msgs: &[Value]) -> Vec<Value> {
    response(msgs, 2)["result"]["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn kind_of(items: &[Value], label: &str) -> Option<i64> {
    items
        .iter()
        .find(|i| i["label"] == json!(label))
        .and_then(|i| i["kind"].as_i64())
}

// CompletionItemKind numbers (LSP spec).
const METHOD: i64 = 2;
const FUNCTION: i64 = 3;
const FIELD: i64 = 5;
const VARIABLE: i64 = 6;
const CLASS: i64 = 7;
const MODULE: i64 = 9;
const PROPERTY: i64 = 10;
const ENUM: i64 = 13;
const KEYWORD: i64 = 14;
const ENUM_MEMBER: i64 = 20;
const CONSTANT: i64 = 21;
const STRUCT: i64 = 22;

#[test]
fn completion_kind_mapping() {
    let msgs = completion_session(json!({}), 20, 0);
    let items = items_of(&msgs);
    assert_eq!(kind_of(&items, "SysUtils"), Some(MODULE), "unit -> Module");
    assert_eq!(kind_of(&items, "TThing"), Some(CLASS), "class -> Class");
    assert_eq!(kind_of(&items, "TRec"), Some(STRUCT), "record -> Struct");
    assert_eq!(
        kind_of(&items, "DoIt"),
        Some(METHOD),
        "class proc -> Method"
    );
    assert_eq!(
        kind_of(&items, "Count"),
        Some(PROPERTY),
        "property -> Property"
    );
    assert_eq!(kind_of(&items, "F"), Some(FIELD), "record field -> Field");
    assert_eq!(kind_of(&items, "G"), Some(VARIABLE), "var -> Variable");
    assert_eq!(kind_of(&items, "MaxN"), Some(CONSTANT), "const -> Constant");
    assert_eq!(kind_of(&items, "TColor"), Some(ENUM), "enum -> Enum");
    assert_eq!(
        kind_of(&items, "clRed"),
        Some(ENUM_MEMBER),
        "enum member -> EnumMember"
    );
    assert_eq!(
        kind_of(&items, "FreeProc"),
        Some(FUNCTION),
        "proc -> Function"
    );
}

#[test]
fn completion_details() {
    let msgs = completion_session(json!({}), 20, 0);
    let items = items_of(&msgs);
    let detail = |label: &str| {
        items
            .iter()
            .find(|i| i["label"] == json!(label))
            .and_then(|i| i["detail"].as_str())
            .unwrap_or("")
            .to_string()
    };
    assert_eq!(detail("SysUtils"), "Unit SysUtils");
    // Declared items show name (label) + type (detail); the source file is
    // not part of the completion item.
    assert_eq!(detail("DoIt"), "TThing.DoIt");
    assert_eq!(detail("F"), "integer");
    assert_eq!(detail("G"), "integer");
    assert_eq!(detail("clRed"), "Enum (TColor)");
}

#[test]
fn completion_snippet_insert_text() {
    let msgs = completion_session(json!({}), 20, 0);
    let items = items_of(&msgs);
    let doit = items.iter().find(|i| i["label"] == json!("DoIt")).unwrap();
    assert_eq!(doit["insertText"], json!("DoIt($0)"));
    assert_eq!(doit["insertTextFormat"], json!(2));
}

#[test]
fn completion_no_snippet_when_disabled() {
    let msgs = completion_session(json!({"insertCompletionsAsSnippets": false}), 20, 0);
    let items = items_of(&msgs);
    let doit = items.iter().find(|i| i["label"] == json!("DoIt")).unwrap();
    assert!(doit.get("insertText").is_none(), "{doit}");
}

#[test]
fn completion_maximum_completions_caps_and_marks_incomplete() {
    let msgs = completion_session(json!({"maximumCompletions": 3}), 20, 0);
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["isIncomplete"], json!(true));
    assert_eq!(result["items"].as_array().unwrap().len(), 3);
}

#[test]
fn completion_ignore_text_completions_drops_keywords() {
    // Default: ignoreTextCompletions=true -> no Keyword items.
    let msgs = completion_session(json!({}), 20, 0);
    let items = items_of(&msgs);
    assert!(
        !items.iter().any(|i| i["kind"] == json!(KEYWORD)),
        "keywords should be dropped by default"
    );
    // Disabled: keywords are offered.
    let msgs = completion_session(json!({"ignoreTextCompletions": false}), 20, 0);
    let items = items_of(&msgs);
    assert!(
        items
            .iter()
            .any(|i| i["kind"] == json!(KEYWORD) && i["label"] == json!("begin")),
        "keywords expected when ignoreTextCompletions=false"
    );
}

#[test]
fn completion_prefix_filters_items() {
    // Line 6 is "    procedure DoIt;"; character 16 sits inside "DoIt" so the
    // prefix is "Do".
    let msgs = completion_session(json!({}), 6, 16);
    let items = items_of(&msgs);
    assert!(
        items.iter().any(|i| i["label"] == json!("DoIt")),
        "{items:?}"
    );
    assert!(
        !items.iter().any(|i| i["label"] == json!("TThing")),
        "TThing does not match prefix Do: {items:?}"
    );
}
