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

const A_PAS: &str =
    "unit A;\ninterface\nprocedure Shared;\nimplementation\nprocedure Shared;\nbegin\nend;\nend.\n";

// Lines (0-based):
// 0 unit B;
// 1 interface
// 2 uses A;
// 3 procedure UseIt;
// 4 implementation
// 5 procedure UseIt;
// 6 begin
// 7   Shared;
// 8 end;
// 9 end.
const B_PAS: &str = "unit B;\ninterface\nuses A;\nprocedure UseIt;\nimplementation\nprocedure UseIt;\nbegin\n  Shared;\nend;\nend.\n";

struct Fixture {
    dir: std::path::PathBuf,
    a_uri: String,
    b_uri: String,
}

fn fixture(tag: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("pascaloxide-refs-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.pas"), A_PAS).unwrap();
    std::fs::write(dir.join("b.pas"), B_PAS).unwrap();
    let a_uri = format!("file://{}/a.pas", dir.to_str().unwrap());
    let b_uri = format!("file://{}/b.pas", dir.to_str().unwrap());
    Fixture { dir, a_uri, b_uri }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn session(fx: &Fixture, extra: &[Value]) -> Vec<Value> {
    let root = format!("file://{}", fx.dir.to_str().unwrap());
    let mut msgs = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": root,
            "capabilities": {}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": fx.b_uri, "languageId": "pascal", "version": 1, "text": B_PAS}
        }}),
    ];
    msgs.extend(extra.iter().cloned());
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    frames(&run_session(&msgs))
}

#[test]
fn references_across_two_files() {
    let fx = fixture("refs");
    let msgs = session(
        &fx,
        &[
            json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/references", "params": {
                "textDocument": {"uri": fx.b_uri},
                "position": {"line": 7, "character": 4},
                "context": {"includeDeclaration": true}
            }}),
        ],
    );
    let result = &response(&msgs, 2)["result"];
    let locations = result.as_array().expect("array of locations");
    // "Shared" occurs twice in a.pas (interface + implementation) and once
    // in b.pas (the call site).
    assert_eq!(locations.len(), 3, "{locations:?}");
    let uris: Vec<&str> = locations
        .iter()
        .map(|l| l["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&fx.a_uri.as_str()), "{uris:?}");
    assert!(uris.contains(&fx.b_uri.as_str()), "{uris:?}");
    // 0-based ranges: the declaration in a.pas is on line 2.
    let decl = locations
        .iter()
        .find(|l| l["uri"] == json!(fx.a_uri) && l["range"]["start"]["line"] == json!(2))
        .expect("declaration location in a.pas");
    assert_eq!(decl["range"]["start"]["character"], json!(10), "{decl}");
}

#[test]
fn rename_produces_per_file_edits() {
    let fx = fixture("rename");
    let msgs = session(
        &fx,
        &[
            json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/rename", "params": {
                "textDocument": {"uri": fx.b_uri},
                "position": {"line": 7, "character": 4},
                "newName": "Renamed"
            }}),
        ],
    );
    let result = &response(&msgs, 2)["result"];
    let changes = result["changes"].as_object().expect("changes map");
    assert_eq!(changes.len(), 2, "per-file changes: {changes:?}");
    let a_edits = changes
        .get(&fx.a_uri)
        .and_then(|v| v.as_array())
        .expect("a.pas edits");
    assert_eq!(a_edits.len(), 2, "{a_edits:?}");
    assert!(a_edits.iter().all(|e| e["newText"] == json!("Renamed")));
    // Per-identifier 0-based ranges.
    assert_eq!(a_edits[0]["range"]["start"]["line"], json!(2));
    assert_eq!(a_edits[0]["range"]["start"]["character"], json!(10));
    assert_eq!(a_edits[0]["range"]["end"]["character"], json!(16));
    let b_edits = changes
        .get(&fx.b_uri)
        .and_then(|v| v.as_array())
        .expect("b.pas edits");
    assert_eq!(b_edits.len(), 1, "{b_edits:?}");
    assert_eq!(b_edits[0]["range"]["start"]["line"], json!(7));
    assert_eq!(b_edits[0]["range"]["start"]["character"], json!(2));
}

// --- Phase C: a "system-like" unit living only on a search path (fake RTL
// dir in a temp dir, injected via -Fu; the workspace holds only the
// tests/fixtures/units pair).

/// Fake `SysUtils` unit declaring TInterfacedObject, consumed by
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

const CONSUMER_SRC: &str = include_str!("fixtures/units/program-consumer.pas");

struct RtlFixture {
    rtl_dir: std::path::PathBuf,
    sysutils_uri: String,
    consumer_uri: String,
}

fn rtl_fixture(tag: &str) -> RtlFixture {
    let dir = std::env::temp_dir().join(format!("pascaloxide-rtl-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rtl = dir.join("rtl");
    std::fs::create_dir_all(&rtl).unwrap();
    std::fs::write(rtl.join("sysutils.pp"), FAKE_SYSUTILS).unwrap();
    let root = format!("file://{}/tests/fixtures/units", env!("CARGO_MANIFEST_DIR"));
    RtlFixture {
        sysutils_uri: format!("file://{}", rtl.join("sysutils.pp").display()),
        rtl_dir: rtl,
        consumer_uri: format!("{root}/program-consumer.pas"),
    }
}

impl Drop for RtlFixture {
    fn drop(&mut self) {
        if let Some(parent) = self.rtl_dir.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}

/// Session over the fixtures/units workspace with the fake rtl dir on the
/// -Fu unit search path.
fn consumer_session(fx: &RtlFixture, extra: &[Value]) -> Vec<Value> {
    let root = format!("file://{}/tests/fixtures/units", env!("CARGO_MANIFEST_DIR"));
    let mut msgs = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": root,
            "capabilities": {},
            "initializationOptions": {"fpcOptions": [format!("-Fu{}", fx.rtl_dir.display())]}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": fx.consumer_uri, "languageId": "pascal", "version": 1, "text": CONSUMER_SRC}
        }}),
    ];
    msgs.extend(extra.iter().cloned());
    msgs.push(json!({"jsonrpc": "2.0", "method": "exit"}));
    frames(&run_session(&msgs))
}

#[test]
fn definition_into_search_path_only_unit() {
    let fx = rtl_fixture("def");
    // TInterfacedObject in `class(TInterfacedObject, ILogger)` on line 13.
    let msgs = consumer_session(
        &fx,
        &[
            json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/definition", "params": {
                "textDocument": {"uri": fx.consumer_uri},
                "position": {"line": 13, "character": 30}
            }}),
        ],
    );
    let result = &response(&msgs, 2)["result"];
    assert_eq!(result["uri"], json!(fx.sysutils_uri), "{result}");
    // Interface declaration of TInterfacedObject on line 3 of sysutils.pp.
    assert_eq!(result["range"]["start"]["line"], json!(3), "{result}");
}

#[test]
fn references_include_search_path_only_unit() {
    let fx = rtl_fixture("refs");
    let msgs = consumer_session(
        &fx,
        &[
            json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/references", "params": {
                "textDocument": {"uri": fx.consumer_uri},
                "position": {"line": 13, "character": 30},
                "context": {"includeDeclaration": true}
            }}),
        ],
    );
    let result = &response(&msgs, 2)["result"];
    let locations = result.as_array().expect("array of locations");
    // "TInterfacedObject" occurs once in the fake sysutils.pp (declaration,
    // line 3) and once in program-consumer.pas (heritage list, line 13).
    assert_eq!(locations.len(), 2, "{locations:?}");
    let uris: Vec<&str> = locations
        .iter()
        .map(|l| l["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&fx.sysutils_uri.as_str()), "{uris:?}");
    assert!(uris.contains(&fx.consumer_uri.as_str()), "{uris:?}");
    let decl = locations
        .iter()
        .find(|l| l["uri"] == json!(fx.sysutils_uri))
        .expect("declaration location in sysutils.pp");
    assert_eq!(decl["range"]["start"]["line"], json!(3), "{decl}");
    assert_eq!(decl["range"]["start"]["character"], json!(2), "{decl}");
}
