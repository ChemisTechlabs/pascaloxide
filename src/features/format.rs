//! Minimal Pascal formatter, shared by the `pasls.formatCode`/`pascaloxide.formatCode`
//! executeCommand and the `pascaloxide format` CLI subcommand.
//! No JCF XML config parsing (PLAN.md §0).

pub fn minimal_format(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut indent = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        let lower = trimmed.to_lowercase();
        let dedent = lower.starts_with("end")
            || lower.starts_with("until")
            || lower.starts_with("except")
            || lower.starts_with("finally");
        if dedent && indent > 0 {
            indent -= 1;
        }
        out.push_str(&"  ".repeat(indent));
        out.push_str(trimmed);
        out.push('\n');
        if lower.starts_with("begin")
            || lower.starts_with("then")
            || lower.starts_with("do")
            || lower.starts_with("repeat")
            || lower.starts_with("try")
            || lower.starts_with("case")
        {
            indent += 1;
        }
    }
    out
}
