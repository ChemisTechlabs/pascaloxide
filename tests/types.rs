//! Port of the testlsp Basic suite (types) and Streaming suite
//! (serde absent-vs-null) per PLAN.md phase 9.

use lsp_types::{
    CompletionItemKind, Diagnostic, DiagnosticSeverity, MessageType, NumberOrString, Position,
    Range, TextDocumentSyncKind, Uri,
};
use pascaloxide::features::general;
use pascaloxide::lsp::jsonrpc::{Id, ResponseError};
use serde_json::json;

#[test]
fn position_range_serde_roundtrip_camel_case() {
    let pos = Position {
        line: 3,
        character: 8,
    };
    let v = serde_json::to_value(pos).unwrap();
    assert_eq!(v, json!({"line": 3, "character": 8}));
    let back: Position = serde_json::from_value(v).unwrap();
    assert_eq!(back, pos);

    let range = Range {
        start: pos,
        end: Position {
            line: 4,
            character: 0,
        },
    };
    let v = serde_json::to_value(range).unwrap();
    assert_eq!(
        v,
        json!({"start": {"line": 3, "character": 8}, "end": {"line": 4, "character": 0}})
    );
}

#[test]
fn uri_file_roundtrip() {
    let uri: Uri = "file:///tmp/project/demo.pas".parse().unwrap();
    assert_eq!(uri.path().as_str(), "/tmp/project/demo.pas");
    assert_eq!(uri.as_str(), "file:///tmp/project/demo.pas");
}

#[test]
fn jsonrpc_id_is_untagged_number_or_string() {
    let n: Id = serde_json::from_value(json!(42)).unwrap();
    assert_eq!(n, Id::Number(42));
    assert_eq!(serde_json::to_value(&n).unwrap(), json!(42));
    let s: Id = serde_json::from_value(json!("_0")).unwrap();
    assert_eq!(s, Id::String("_0".to_string()));
    assert_eq!(serde_json::to_value(&s).unwrap(), json!("_0"));
}

#[test]
fn response_error_omits_data_when_none() {
    let err = ResponseError::new(-32602, "bad params");
    let v = serde_json::to_value(&err).unwrap();
    assert_eq!(v, json!({"code": -32602, "message": "bad params"}));
    assert!(
        v.get("data").is_none(),
        "absent data must not serialize: {v}"
    );

    let mut err = ResponseError::new(-32603, "boom");
    err.data = Some(json!({"detail": 1}));
    let v = serde_json::to_value(&err).unwrap();
    assert_eq!(v["data"], json!({"detail": 1}));
}

#[test]
fn diagnostic_omits_optional_fields_when_none() {
    let d = Diagnostic {
        range: Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 0,
                character: 1,
            },
        },
        severity: None,
        code: None,
        source: None,
        message: "syntax error".to_string(),
        ..Default::default()
    };
    let v = serde_json::to_value(&d).unwrap();
    assert!(v.get("severity").is_none());
    assert!(v.get("code").is_none());
    assert!(v.get("source").is_none());
    assert_eq!(v["message"], "syntax error");

    let d = Diagnostic {
        severity: Some(DiagnosticSeverity::ERROR),
        code: Some(NumberOrString::Number(1)),
        ..d
    };
    let v = serde_json::to_value(&d).unwrap();
    assert_eq!(v["severity"], 1);
    assert_eq!(v["code"], 1);
}

#[test]
fn capabilities_match_locked_surface() {
    let caps = general::capabilities();
    let v = serde_json::to_value(&caps).unwrap();
    // Full sync (locked), with openClose + save advertised (phase B)
    assert_eq!(
        v["textDocumentSync"],
        json!({"openClose": true, "change": 1, "save": true})
    );
    assert_eq!(
        serde_json::to_value(TextDocumentSyncKind::FULL).unwrap(),
        json!(1)
    );
    // completion triggers . ^
    assert_eq!(
        v["completionProvider"]["triggerCharacters"],
        json!([".", "^"])
    );
    // signatureHelp triggers ( ) ,
    assert_eq!(
        v["signatureHelpProvider"]["triggerCharacters"],
        json!(["(", ")", ","])
    );
    // rename prepareProvider
    assert_eq!(v["renameProvider"]["prepareProvider"], json!(true));
    // 5 commands x 2 aliases
    let cmds = v["executeCommandProvider"]["commands"].as_array().unwrap();
    assert_eq!(cmds.len(), 10);
    assert!(cmds.contains(&json!("pasls.completeCode")));
    assert!(cmds.contains(&json!("pascaloxide.removeUnusedUnits")));
    // NOT advertised
    assert!(v.get("codeActionProvider").is_none());
    assert!(v.get("inlayHintProvider").is_none());
    assert!(v.get("documentFormattingProvider").is_none());
    assert!(v.get("semanticTokensProvider").is_none());
}

#[test]
fn enum_scalar_values_match_spec() {
    let ser = |k: CompletionItemKind| serde_json::to_value(k).unwrap();
    assert_eq!(serde_json::to_value(MessageType::ERROR).unwrap(), json!(1));
    assert_eq!(ser(CompletionItemKind::MODULE), json!(9));
    assert_eq!(ser(CompletionItemKind::CLASS), json!(7));
    assert_eq!(ser(CompletionItemKind::KEYWORD), json!(14));
}
