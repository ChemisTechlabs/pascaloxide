use pascaloxide::pascal::directives::{SENTINEL_END_LINE, compute_inactive_regions};

#[test]
fn inactive_ifdef_branch_is_reported() {
    let text = "program P;\n{$IFDEF FOO}\nvar x: integer;\n{$ENDIF}\nbegin\nend.\n";
    let regions = compute_inactive_regions(text, &[]);
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].start_line, 2);
    assert_eq!(regions[0].end_line, 4);
}

#[test]
fn defined_symbol_activates_branch() {
    let text = "{$DEFINE FOO}\n{$IFDEF FOO}\nvar x: integer;\n{$ENDIF}\n";
    assert!(compute_inactive_regions(text, &[]).is_empty());
}

#[test]
fn initial_defines_seed_the_evaluator() {
    let text = "{$IFDEF FOO}\nvar x: integer;\n{$ENDIF}\n";
    assert!(compute_inactive_regions(text, &["FOO".to_string()]).is_empty());
    let regions = compute_inactive_regions(text, &[]);
    assert_eq!(regions.len(), 1);
}

#[test]
fn unclosed_if_uses_sentinel_end_line() {
    let text = "{$IFDEF FOO}\nvar x: integer;\n";
    let regions = compute_inactive_regions(text, &[]);
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].end_line, SENTINEL_END_LINE);
}

#[test]
fn if_expression_evaluation() {
    let text = "{$IF defined(FOO) and not false}\n{$IFDEF BAR}\n{$ENDIF}\n{$ENDIF}\n";
    let regions = compute_inactive_regions(text, &[]);
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].start_line, 1);
    assert_eq!(regions[0].end_line, 4);
}

#[test]
fn no_directives_no_regions() {
    assert!(compute_inactive_regions("program P;\nbegin\nend.\n", &[]).is_empty());
}
