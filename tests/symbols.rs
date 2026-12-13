use pascaloxide::pascal::parse::parse;
use pascaloxide::semantic::symbols::{extract, flatten};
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

fn symbol_session(src: &str, initialization_options: Value, request: Value) -> String {
    run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}},
            "initializationOptions": initialization_options
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": "file:///tmp/project/oop-demo.pas", "languageId": "pascal", "version": 1, "text": src}
        }}),
        request,
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ])
}

fn document_symbol_request(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/documentSymbol", "params": {
        "textDocument": {"uri": "file:///tmp/project/oop-demo.pas"}
    }})
}

const OOP_DEMO: &str = include_str!("fixtures/oop/oop-demo.pas");

#[test]
fn document_symbol_returns_nested_symbols_for_capable_client() {
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": "file:///tmp/project",
            "capabilities": {"textDocument": {"documentSymbol": {"hierarchicalDocumentSymbolSupport": true}}}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": "file:///tmp/project/oop-demo.pas", "languageId": "pascal", "version": 1, "text": OOP_DEMO}
        }}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/documentSymbol", "params": {
            "textDocument": {"uri": "file:///tmp/project/oop-demo.pas"}
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(out.contains("Animal"), "variable symbol missing: {out}");
    assert!(
        out.contains("\"kind\":13"),
        "SymbolKind.Variable=13 expected: {out}"
    );
    assert!(
        out.contains("Meta"),
        "second variable symbol missing: {out}"
    );
    // Hierarchical client: nested DocumentSymbol array, no flat locations.
    assert!(
        !out.contains("\"location\""),
        "nested DocumentSymbol expected: {out}"
    );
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
            "textDocument": {"uri": "file:///tmp/project/oop-demo.pas", "languageId": "pascal", "version": 1, "text": OOP_DEMO}
        }}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/documentSymbol", "params": {
            "textDocument": {"uri": "file:///tmp/project/oop-demo.pas"}
        }}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    assert!(
        out.contains("\"location\""),
        "flat SymbolInformation expected: {out}"
    );
    assert!(out.contains("Animal"), "{out}");
}

#[test]
fn workspace_symbol_scans_workspace_folder() {
    let dir = std::env::temp_dir().join(format!("pascaloxide-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("unit1.pas"), OOP_DEMO).unwrap();
    let root = format!("file://{}", dir.to_str().unwrap());
    let out = run_session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "rootUri": root,
            "capabilities": {}
        }}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "workspace/symbol", "params": {"query": "animal"}}),
        json!({"jsonrpc": "2.0", "method": "exit"}),
    ]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(out.contains("Animal"), "workspace symbol missing: {out}");
}

#[test]
fn exclude_symbols_filters_fields_and_constants() {
    let src = "unit Sym;\ninterface\ntype\n  TRec = record\n    FVal: integer;\n  end;\nconst\n  MaxN = 10;\nprocedure DoIt;\nimplementation\nend.\n";
    let out = symbol_session(
        src,
        json!({"excludeSymbols": ["fields", "constants"]}),
        document_symbol_request(2),
    );
    assert!(out.contains("TRec"), "{out}");
    assert!(out.contains("DoIt"), "{out}");
    assert!(!out.contains("FVal"), "field should be excluded: {out}");
    assert!(!out.contains("MaxN"), "constant should be excluded: {out}");
}

#[test]
fn exclude_symbols_drops_section_containers() {
    let src = "unit Sym;\ninterface\ntype\n  TThing = class\n  public\n    procedure DoIt;\n  end;\nimplementation\nend.\n";
    let out = symbol_session(
        src,
        json!({"excludeSymbols": ["sectionContainers"]}),
        document_symbol_request(2),
    );
    assert!(out.contains("DoIt"), "{out}");
    assert!(
        !out.contains("public"),
        "section container should be excluded: {out}"
    );
}

#[test]
fn suffix_overload_policy_appends_dollar_n() {
    let src = "unit Ov;\ninterface\nprocedure Foo(a: integer);\nprocedure Foo(a: string);\nimplementation\nend.\n";
    let out = symbol_session(src, json!({}), document_symbol_request(2));
    assert!(out.contains("\"Foo\""), "{out}");
    assert!(out.contains("Foo$1"), "suffix expected: {out}");
}

#[test]
fn ignore_overload_policy_drops_duplicates() {
    let src = "unit Ov;\ninterface\nprocedure Foo(a: integer);\nprocedure Foo(a: string);\nimplementation\nend.\n";
    let out = symbol_session(
        src,
        json!({"overloadPolicy": "Ignore"}),
        document_symbol_request(2),
    );
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    let names: Vec<&str> = result
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Foo"], "{names:?}");
}

#[test]
fn selection_range_is_the_identifier_name_node() {
    // TThing is declared at line 3, columns 2..8.
    let src = "unit Sel;\ninterface\ntype\n  TThing = class\n  end;\nimplementation\nend.\n";
    let out = symbol_session(src, json!({}), document_symbol_request(2));
    let msgs = frames(&out);
    let result = &response(&msgs, 2)["result"];
    let t = result
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == json!("TThing"))
        .unwrap();
    assert_eq!(t["selectionRange"]["start"]["line"], json!(3));
    assert_eq!(t["selectionRange"]["start"]["character"], json!(2));
    assert_eq!(t["selectionRange"]["end"]["character"], json!(8));
    // The whole-node range still covers the class body.
    assert!(t["range"]["end"]["line"].as_u64().unwrap() > 3, "{t}");
}

/// (name, signature) pairs of every declaration in `src`, in flatten order.
fn signatures_of(src: &str) -> Vec<(String, String)> {
    let (tree, _) = parse(src);
    let mut flat = Vec::new();
    flatten(&extract(src, &tree), &mut flat);
    flat.into_iter().map(|d| (d.name, d.signature)).collect()
}

fn signature_of(src: &str, name: &str) -> String {
    signatures_of(src)
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no decl named {name}"))
        .1
}

#[test]
fn signature_var_const_type_sections() {
    let src = "unit S;\ninterface\ntype\n  TColor = (clRed, clGreen);\nconst\n  C: Integer = 42;\n  D = 'x';\nvar\n  a, b: Integer = 0;\nprocedure Foo;\nimplementation\nend.\n";
    assert_eq!(
        signature_of(src, "TColor"),
        "type TColor = (clRed, clGreen);"
    );
    assert_eq!(signature_of(src, "C"), "const C: Integer = 42;");
    // Type is optional on constants.
    assert_eq!(signature_of(src, "D"), "const D = 'x';");
    // Multi-name declarator: raw slice with the `var` keyword prepended.
    // (names_of only yields the first name of a shared declarator; the
    // signature still shows the whole `a, b: Integer = 0;` slice.)
    assert_eq!(signature_of(src, "a"), "var a, b: Integer = 0;");
    // Everything else keeps the raw trimmed slice.
    assert_eq!(signature_of(src, "Foo"), "procedure Foo;");
}

#[test]
fn signature_var_split_declarators_are_per_declarator() {
    let src = "unit S;\ninterface\nvar\n  a: Integer;\n  b: String;\nimplementation\nend.\n";
    assert_eq!(signature_of(src, "a"), "var a: Integer;");
    assert_eq!(signature_of(src, "b"), "var b: String;");
}

#[test]
fn signature_of_static_var_in_var_section() {
    let src = "program P;\nvar\n  counter: Integer;\n  static shared: Int128 = 0;\nbegin\nend.\n";
    assert_eq!(signature_of(src, "shared"), "static shared: Int128 = 0;");
    assert_eq!(signature_of(src, "counter"), "var counter: Integer;");
}

#[test]
fn signature_of_proc_params_includes_type() {
    let src = "unit S;\ninterface\nfunction Multiply(A, B: Integer): Integer;\nprocedure Log(const Msg: string);\nimplementation\nend.\n";
    // `A, B: Integer` is one declArg whose type applies to both names.
    assert_eq!(signature_of(src, "A"), "A: Integer");
    assert_eq!(signature_of(src, "B"), "B: Integer");
    // const/var/out keyword is kept in front.
    assert_eq!(signature_of(src, "Msg"), "const Msg: string");
}
