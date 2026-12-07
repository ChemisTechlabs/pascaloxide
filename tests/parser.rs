use pascaloxide::pascal::parse::parse;

#[test]
fn grammar_examples_parse_without_errors() {
    for file in [
        "foo.pas",
        "lambdas.pas",
        "declarations.pp",
        "preprocessor_unit.pp",
        "unleashed.pas",
    ] {
        let path = format!("tests/fixtures/{file}");
        let text = std::fs::read_to_string(&path).unwrap();
        let (_, errors) = parse(&text);
        assert!(errors.is_empty(), "{path}: {errors:?}");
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
