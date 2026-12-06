//! Doc-comment extraction for hover (PLAN.md §6.4, GetPasDocComments
//! equivalent). Hand-rolled line scanner — no regex crate.
//!
//! Recognized comment forms: `///` (and `//`) line comments, `{ ... }` and
//! `(* ... *)` block comments (single- or multi-line). `{$...}` compiler
//! directives are skipped without breaking the contiguous block.

/// Collect the contiguous comment block immediately above the byte offset
/// `decl_start` in `text`, strip the comment markers, and return the docs.
///
/// `decl_start` is the byte offset of the start of the declaration node the
/// docs belong to. Blank lines and any other non-comment line end the block.
pub fn doc_comments(text: &str, decl_start: usize) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    // Byte offset of each line start.
    let mut offsets = Vec::with_capacity(lines.len());
    let mut acc = 0usize;
    for line in &lines {
        offsets.push(acc);
        acc += line.len();
    }
    let start = decl_start.min(text.len());
    // Index of the line containing `start`.
    let mut decl_line = lines.len().saturating_sub(1);
    for (i, off) in offsets.iter().enumerate() {
        if *off <= start {
            decl_line = i;
        } else {
            break;
        }
    }
    let mut collected: Vec<String> = Vec::new();
    let mut i = decl_line;
    while i > 0 {
        i -= 1;
        let line = lines[i].trim();
        if line.is_empty() {
            break;
        }
        if line.starts_with("{$") {
            // Compiler directive: not a doc comment, but does not break the
            // block either.
            continue;
        }
        if let Some(rest) = line.strip_prefix("///") {
            collected.push(rest.trim().to_string());
            continue;
        }
        if let Some(rest) = line.strip_prefix("//") {
            collected.push(rest.trim().to_string());
            continue;
        }
        if line.starts_with('{') && line.ends_with('}') && line.len() >= 2 {
            collected.push(strip_block(line, "{", "}"));
            continue;
        }
        if line.starts_with("(*") && line.ends_with("*)") && line.len() >= 4 {
            collected.push(strip_block(line, "(*", "*)"));
            continue;
        }
        if line.ends_with('}') || line.ends_with("*)") {
            // Multi-line block comment: walk up to the line that opens it.
            let (open, close) = if line.ends_with('}') {
                ("{", "}")
            } else {
                ("(*", "*)")
            };
            let mut block = line.to_string();
            loop {
                if i == 0 {
                    break;
                }
                i -= 1;
                let upper = lines[i].trim();
                block = format!("{upper}\n{block}");
                if upper.contains(open) {
                    break;
                }
            }
            collected.push(strip_block(&block, open, close));
            continue;
        }
        break;
    }
    collected.reverse();
    collected.join("\n")
}

/// Remove the opening/closing markers from a (possibly multi-line) block
/// comment and trim the remaining text.
fn strip_block(block: &str, open: &str, close: &str) -> String {
    let inner = block
        .trim_start()
        .strip_prefix(open)
        .unwrap_or(block.trim_start());
    let inner = inner
        .trim_end()
        .strip_suffix(close)
        .unwrap_or(inner.trim_end());
    inner.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::doc_comments;

    #[test]
    fn line_comments_above_decl() {
        let src = "unit U;\ninterface\n/// Does it.\n/// Second line.\nprocedure DoIt;\nend.\n";
        let offset = src.find("procedure DoIt;").unwrap();
        assert_eq!(doc_comments(src, offset), "Does it.\nSecond line.");
    }

    #[test]
    fn block_comments_above_decl() {
        let src = "unit U;\ninterface\n{ Block doc }\n(* paren doc *)\nvar\n  X: integer;\nend.\n";
        // `var` keyword line is not a comment, so only the block directly
        // above X is collected when starting at X; starting at `var` collects
        // both comment lines.
        let offset = src.find("var\n").unwrap();
        assert_eq!(doc_comments(src, offset), "Block doc\nparen doc");
    }

    #[test]
    fn multiline_block_comment() {
        let src = "unit U;\ninterface\n{\n  Multi\n  line\n}\nprocedure P;\nend.\n";
        let offset = src.find("procedure P;").unwrap();
        assert_eq!(doc_comments(src, offset), "Multi\nline");
    }

    #[test]
    fn no_comment_returns_empty() {
        let src = "unit U;\ninterface\nprocedure P;\nend.\n";
        let offset = src.find("procedure P;").unwrap();
        assert_eq!(doc_comments(src, offset), "");
    }

    #[test]
    fn directive_does_not_break_block() {
        let src = "unit U;\ninterface\n/// Doc.\n{$mode objfpc}\nprocedure P;\nend.\n";
        let offset = src.find("procedure P;").unwrap();
        assert_eq!(doc_comments(src, offset), "Doc.");
    }
}
