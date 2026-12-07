use pascaloxide::pascal::parse::parse;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Pascal source extensions covered by the fixture walk.
const SOURCE_EXTENSIONS: [&str; 5] = ["pas", "pp", "p", "lpr", "dpr"];

/// Recursively collect fixture sources under `dir`, sorted for stable output.
fn collect_fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_fixtures(&path, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| SOURCE_EXTENSIONS.contains(&ext))
        {
            out.push(path);
        }
    }
}

#[test]
fn all_fixtures_parse_without_errors() {
    let root = Path::new("tests/fixtures");
    let mut files = Vec::new();
    collect_fixtures(root, &mut files);
    assert!(
        !files.is_empty(),
        "no fixture sources found under {}",
        root.display()
    );
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let (_, errors) = parse(&text);
        assert!(errors.is_empty(), "{}: {errors:?}", path.display());
    }
}

#[test]
fn broken_source_reports_error_positions() {
    let (_, errors) = parse("program Broken;\nbegin\n  x := ;\nend.\n");
    assert!(!errors.is_empty());
    assert!(errors.iter().all(|e| e.line < 10 && e.col < 20));
}

#[test]
fn error_count_is_capped_at_50() {
    let mut text = String::from("program P;\nbegin\n");
    for _ in 0..200 {
        text.push_str("  ; ; ;\n");
    }
    text.push_str("end.\n");
    let (_, errors) = parse(&text);
    assert!(errors.len() <= pascaloxide::pascal::parse::MAX_ERROR_COUNT);
}

#[test]
fn error_node_message_names_the_unexpected_token() {
    // `x := ;` — tree-sitter wraps the `:=` in an ERROR node whose first named
    // child is the kAssign token.
    let (_, errors) = parse("program Broken;\nbegin\n  x := ;\nend.\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!((errors[0].line, errors[0].col), (2, 4), "{errors:?}");
    assert_eq!(errors[0].message, "unexpected kAssign ':='", "{errors:?}");
}

#[test]
fn missing_node_message_uses_human_kind() {
    // `program ;` — the module name identifier is missing.
    let (_, errors) = parse("program ;\nbegin\nend.\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!((errors[0].line, errors[0].col), (0, 8), "{errors:?}");
    assert_eq!(errors[0].message, "expected an identifier", "{errors:?}");

    // unclosed inner `begin` — the missing kEnd reads as `end`.
    let (_, errors) = parse("program P;\nbegin\n  begin\nend.\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].message, "expected end", "{errors:?}");
}

#[test]
fn error_node_without_named_children_uses_its_own_text() {
    // `x := 1)` — the stray `)` forms an ERROR node with no named children.
    let (_, errors) = parse("program P;\nbegin\n  x := 1);\nend.\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].message, "syntax error near ')'", "{errors:?}");
}

#[test]
fn long_snippets_are_trimmed_and_truncated_with_ellipsis() {
    // ERROR node with no named children and 26 dots of its own text.
    let (_, errors) = parse("program P;\nbegin\n  ..........................;\nend.\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        errors[0].message,
        format!("syntax error near '{}…'", ".".repeat(24)),
        "{errors:?}"
    );

    // ERROR node whose first named child is a 76-char identifier.
    let long_ident = "a".repeat(76);
    let src = format!("program P;\nbegin\n  writeln({long_ident}, ;\nend.\n");
    let (_, errors) = parse(&src);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        errors[0].message,
        format!("unexpected identifier '{}…'", "a".repeat(24)),
        "{errors:?}"
    );
}

#[test]
fn errors_at_identical_line_col_are_deduplicated() {
    // This soup yields both a missing `:` and an ERROR node starting at (2,16).
    let (_, errors) = parse("program P;\nbegin\n  ; 1 ) writeln var then ) ; writeln \nend.\n");
    assert!(!errors.is_empty());
    let mut seen = HashSet::new();
    for e in &errors {
        assert!(
            seen.insert((e.line, e.col)),
            "duplicate position: {errors:?}"
        );
    }
    assert_eq!(errors.len(), 2, "{errors:?}");
}
