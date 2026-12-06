use pascaloxide::server::settings::{ServerSettings, expand_macros};

#[test]
fn defaults_match_locked_scope() {
    let s = ServerSettings::default();
    assert!(s.check_syntax);
    assert!(s.publish_diagnostics);
    assert_eq!(s.maximum_completions, 200);
    assert_eq!(s.overload_policy, "Suffix");
    assert!(s.insert_completions_as_snippets);
    assert!(s.workspace_symbols);
    assert!(s.document_symbols);
    assert!(s.ignore_text_completions);
    assert!(s.check_inactive_regions);
    assert!(!s.flat_symbol_mode);
    assert_eq!(s.scan_file_patterns.len(), 6);
}

#[test]
fn initialization_options_override_defaults() {
    let s = ServerSettings::from_initialization_options(Some(serde_json::json!({
        "checkSyntax": false,
        "maximumCompletions": -1
    })));
    assert!(!s.check_syntax);
    assert_eq!(s.maximum_completions, -1);
    assert!(s.publish_diagnostics);
}

#[test]
fn macro_expansion_all_four_forms() {
    assert_eq!(expand_macros("$tmpdir/x", "/t", "/r"), "/t/x");
    assert_eq!(expand_macros("$TMPDIR/x", "/t", "/r"), "/t/x");
    assert_eq!(expand_macros("$(tmpdir)/x", "/t", "/r"), "/t/x");
    assert_eq!(expand_macros("$(TMPDIR)/x", "/t", "/r"), "/t/x");
    assert_eq!(expand_macros("-Fu$(root)/src", "/t", "/r"), "-Fu/r/src");
    assert_eq!(expand_macros("$root", "/t", "/r"), "/r");
}
