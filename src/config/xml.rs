//! Minimal hand-rolled XML helpers (no new dependencies): start-tag lookup and
//! attribute parsing, enough for Lazarus `environmentoptions.xml`,
//! `fpcdefines.xml` and `.lpi`/`.lpk` project files.

/// Find the first start-tag `name` in `xml` (case-insensitive element match).
/// Returns the tag body between `<name` and the closing `>`, without the angle
/// brackets, e.g. `RealCompiler OS="linux" CPU="x86_64"/`.
pub fn find_element_tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    find_element_tags(xml, name).into_iter().next()
}

/// Find every start-tag `name` in `xml`, in document order.
pub fn find_element_tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after_lt = &xml[lt + 1..];
        // Skip comments, doctypes, processing instructions and closing tags.
        if after_lt.starts_with('!') || after_lt.starts_with('?') || after_lt.starts_with('/') {
            pos = lt + 1;
            continue;
        }
        if starts_with_name(after_lt, name)
            && let Some(end) = tag_end(xml, lt + 1 + name.len())
        {
            out.push(&xml[lt + 1..end]);
            pos = end + 1;
        } else {
            pos = lt + 1;
        }
    }
    out
}

/// Parse the attributes of a tag body (no angle brackets), e.g.
/// `CompilerOptions SearchPaths="..."` -> `[("SearchPaths", "...")]`.
/// Attribute names are matched case-insensitively by [`attr`].
pub fn parse_attrs(tag: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    // Skip the element name.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = tag.get(name_start..i).unwrap_or("");
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        let value = if quote == b'"' || quote == b'\'' {
            i += 1;
            let value_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let value = tag.get(value_start..i).unwrap_or("");
            if i < bytes.len() {
                i += 1;
            }
            value
        } else {
            let value_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'/' {
                i += 1;
            }
            tag.get(value_start..i).unwrap_or("")
        };
        if !name.is_empty() {
            attrs.push((name.to_string(), unescape(value)));
        }
    }
    attrs
}

/// Look up attribute `name` (case-insensitive) in a parsed attribute list.
pub fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Attribute `attr` of the first `element` start-tag in `xml`.
pub fn element_attr(xml: &str, element: &str, attr_name: &str) -> Option<String> {
    let tag = find_element_tag(xml, element)?;
    let attrs = parse_attrs(tag);
    attr(&attrs, attr_name).map(|v| v.to_string())
}

/// Attribute `attr` of every `element` start-tag in `xml`, in document order.
pub fn element_attrs_all(xml: &str, element: &str, attr_name: &str) -> Vec<String> {
    find_element_tags(xml, element)
        .iter()
        .filter_map(|tag| {
            let attrs = parse_attrs(tag);
            attr(&attrs, attr_name).map(|v| v.to_string())
        })
        .collect()
}

/// True when `s` starts with the element name `name` followed by a tag
/// boundary (whitespace, `>` or `/`).
fn starts_with_name(s: &str, name: &str) -> bool {
    match s.get(..name.len()) {
        Some(prefix) if prefix.eq_ignore_ascii_case(name) => s.get(name.len()..).is_some_and(|c| {
            c.starts_with(|ch: char| ch.is_whitespace() || ch == '>' || ch == '/')
        }),
        _ => false,
    }
}

/// Index of the `>` closing the tag that starts at `from`, honoring quoted
/// attribute values.
fn tag_end(xml: &str, from: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut i = from;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b'>' {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Resolve the five predefined XML entities.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let mut matched = false;
        for (pat, rep) in [
            ("amp;", "&"),
            ("lt;", "<"),
            ("gt;", ">"),
            ("quot;", "\""),
            ("apos;", "'"),
        ] {
            if let Some(r) = after.strip_prefix(pat) {
                out.push_str(rep);
                rest = r;
                matched = true;
                break;
            }
        }
        if !matched {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
