pub const SENTINEL_END_LINE: u32 = 999999;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InactiveRegion {
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

struct OpenBranch {
    active: bool,
    region_start: Option<(u32, u32)>,
}

/// Compute inactive regions, seeded with `initial_defines` (the resolved
/// config defines: platform defines, fpcdefines.xml, -d/-u switches).
pub fn compute_inactive_regions(text: &str, initial_defines: &[String]) -> Vec<InactiveRegion> {
    let directives = scan_directives(text);
    let mut regions = Vec::new();
    let mut defines: Vec<String> = initial_defines.to_vec();
    let mut stack: Vec<OpenBranch> = Vec::new();
    let mut branch_active = true;

    for d in &directives {
        let parent_active = branch_active;
        match d.kind {
            "IF" | "IFDEF" | "IFNDEF" => {
                let cond = if d.kind == "IFDEF" {
                    d.cond
                        .as_deref()
                        .map(|c| defines.iter().any(|x| x == c))
                        .unwrap_or(false)
                } else if d.kind == "IFNDEF" {
                    d.cond
                        .as_deref()
                        .map(|c| !defines.iter().any(|x| x == c))
                        .unwrap_or(false)
                } else {
                    eval_expr(d.cond.as_deref().unwrap_or(""), &defines)
                };
                let active = parent_active && cond;
                let region_start = if parent_active && !active {
                    Some((d.line, d.col0 + d.len as u32 + 2))
                } else {
                    None
                };
                stack.push(OpenBranch {
                    active,
                    region_start,
                });
                branch_active = active;
            }
            "ELSE" => {
                if let Some(top) = stack.last_mut() {
                    if let Some((sl, sc)) = top.region_start.take() {
                        regions.push(InactiveRegion {
                            start_line: sl,
                            start_col: sc,
                            end_line: d.line,
                            end_col: d.col0 + 1,
                        });
                    }
                    let now_active = parent_active && !top.active;
                    if parent_active && !now_active {
                        top.region_start = Some((d.line, d.col0 + d.len as u32 + 2));
                    }
                    top.active = now_active;
                    branch_active = now_active;
                }
            }
            "ELSEIF" => {
                if let Some(top) = stack.last_mut() {
                    if let Some((sl, sc)) = top.region_start.take() {
                        regions.push(InactiveRegion {
                            start_line: sl,
                            start_col: sc,
                            end_line: d.line,
                            end_col: d.col0 + 1,
                        });
                    }
                    let cond = eval_expr(d.cond.as_deref().unwrap_or(""), &defines);
                    let now_active = parent_active && !top.active && cond;
                    if parent_active && !now_active {
                        top.region_start = Some((d.line, d.col0 + d.len as u32 + 2));
                    }
                    top.active = now_active;
                    branch_active = now_active;
                }
            }
            "ENDIF" => {
                if let Some(top) = stack.pop() {
                    if let Some((sl, sc)) = top.region_start {
                        regions.push(InactiveRegion {
                            start_line: sl,
                            start_col: sc,
                            end_line: d.line,
                            end_col: d.col0 + 1,
                        });
                    }
                    branch_active = stack.iter().all(|b| b.active);
                }
            }
            "DEFINE" => {
                if let Some(name) = &d.cond
                    && branch_active
                    && !defines.contains(name)
                {
                    defines.push(name.clone());
                }
            }
            "UNDEF" => {
                if let Some(name) = &d.cond {
                    defines.retain(|x| x != name);
                }
            }
            _ => {}
        }
    }

    for top in &stack {
        if let Some((sl, sc)) = top.region_start {
            regions.push(InactiveRegion {
                start_line: sl,
                start_col: sc,
                end_line: SENTINEL_END_LINE,
                end_col: 1,
            });
        }
    }
    regions
}

struct RawDirective {
    kind: &'static str,
    cond: Option<String>,
    line: u32,
    col0: u32,
    len: usize,
}

fn scan_directives(text: &str) -> Vec<RawDirective> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut line: u32 = 1;
    let mut col0: u32 = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\n' {
            line += 1;
            col0 = 0;
            i += 1;
            continue;
        }
        let directive = if c == b'{' && bytes.get(i + 1) == Some(&b'$') {
            Some((i, 0usize, 1usize))
        } else if (c == b'(' && bytes.get(i + 1) == Some(&b'*') && bytes.get(i + 2) == Some(&b'$'))
            || (c == b'/' && bytes.get(i + 1) == Some(&b'/') && bytes.get(i + 2) == Some(&b'$'))
        {
            Some((i, 0usize, 2usize))
        } else {
            None
        };
        if let Some((start, _kind, offset)) = directive {
            let content_start = start + 1 + offset;
            let mut j = content_start;
            let mut name = String::new();
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                name.push(bytes[j] as char);
                j += 1;
            }
            let kind: &'static str = match name.to_ascii_uppercase().as_str() {
                "IF" => "IF",
                "IFDEF" => "IFDEF",
                "IFNDEF" => "IFNDEF",
                "ELSE" => "ELSE",
                "ELSEIF" => "ELSEIF",
                "ENDIF" => "ENDIF",
                "DEFINE" => "DEFINE",
                "UNDEF" => "UNDEF",
                _ => {
                    advance(&mut i, &mut line, &mut col0, bytes, start + 1);
                    continue;
                }
            };
            let rest_start = j;
            while j < bytes.len() && bytes[j] != b'\n' {
                if kind == "IF" || kind == "ELSEIF" {
                    if bytes[j] == b'}' || (bytes[j] == b'*' && bytes.get(j + 1) == Some(&b')')) {
                        break;
                    }
                } else if bytes[j] == b'}' || (bytes[j] == b'*' && bytes.get(j + 1) == Some(&b')'))
                {
                    break;
                }
                j += 1;
            }
            let cond_text = text[rest_start..j].trim().to_string();
            let cond = if cond_text.is_empty() {
                None
            } else {
                Some(cond_text)
            };
            let len = j - start;
            out.push(RawDirective {
                kind,
                cond,
                line,
                col0,
                len,
            });
            advance(&mut i, &mut line, &mut col0, bytes, j.max(start + 1));
            continue;
        }
        if c == b'\n' {
            line += 1;
            col0 = 0;
        } else {
            col0 += 1;
        }
        i += 1;
    }
    out
}

fn advance(i: &mut usize, line: &mut u32, col0: &mut u32, bytes: &[u8], target: usize) {
    while *i < target && *i < bytes.len() {
        if bytes[*i] == b'\n' {
            *line += 1;
            *col0 = 0;
        } else {
            *col0 += 1;
        }
        *i += 1;
    }
}

fn eval_expr(expr: &str, defines: &[String]) -> bool {
    let tokens = lex_expr(expr);
    let mut pos = 0usize;
    parse_or(&tokens, &mut pos, defines)
}

fn lex_expr(expr: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'(' || c == b')' {
            tokens.push((c as char).to_string());
            i += 1;
        } else {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(expr[start..i].to_string());
        }
    }
    tokens
}

fn parse_or(tokens: &[String], pos: &mut usize, defines: &[String]) -> bool {
    let mut value = parse_and(tokens, pos, defines);
    while tokens.get(*pos).map(|t| t.eq_ignore_ascii_case("or")) == Some(true) {
        *pos += 1;
        let rhs = parse_and(tokens, pos, defines);
        value = value || rhs;
    }
    value
}

fn parse_and(tokens: &[String], pos: &mut usize, defines: &[String]) -> bool {
    let mut value = parse_unary(tokens, pos, defines);
    while tokens.get(*pos).map(|t| t.eq_ignore_ascii_case("and")) == Some(true) {
        *pos += 1;
        let rhs = parse_unary(tokens, pos, defines);
        value = value && rhs;
    }
    value
}

fn parse_unary(tokens: &[String], pos: &mut usize, defines: &[String]) -> bool {
    if tokens.get(*pos).map(|t| t.eq_ignore_ascii_case("not")) == Some(true) {
        *pos += 1;
        return !parse_unary(tokens, pos, defines);
    }
    parse_primary(tokens, pos, defines)
}

fn parse_primary(tokens: &[String], pos: &mut usize, defines: &[String]) -> bool {
    if tokens.get(*pos).map(|t| t == "(") == Some(true) {
        *pos += 1;
        let value = parse_or(tokens, pos, defines);
        if tokens.get(*pos).map(|t| t == ")") == Some(true) {
            *pos += 1;
        }
        return value;
    }
    let token = match tokens.get(*pos) {
        Some(t) => t.clone(),
        None => return false,
    };
    *pos += 1;
    let upper = token.to_ascii_uppercase();
    if upper == "TRUE" {
        true
    } else if upper == "FALSE" {
        false
    } else if upper == "DEFINED" {
        if tokens.get(*pos).map(|t| t == "(") == Some(true) {
            *pos += 1;
            let name = tokens.get(*pos).cloned().unwrap_or_default();
            *pos += 1;
            if tokens.get(*pos).map(|t| t == ")") == Some(true) {
                *pos += 1;
            }
            defines.iter().any(|d| d.eq_ignore_ascii_case(&name))
        } else {
            defines.iter().any(|d| d.eq_ignore_ascii_case(&token))
        }
    } else {
        defines.iter().any(|d| d.eq_ignore_ascii_case(&token))
    }
}
