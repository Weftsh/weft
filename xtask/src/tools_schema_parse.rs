//! Extract and normalize Rust `SCHEMA_HINT` raw strings and TS `REQUEST_SCHEMA_HINT` object literals.

/// `/api/tools/<slug>` from the module's first doc comment.
pub(crate) fn tool_slug_from_rust(text: &str) -> Option<String> {
    for line in text.lines().take(20) {
        if let Some(rest) = line.trim().strip_prefix("//!")
            && let Some(idx) = rest.find("/api/tools/")
        {
            let after = &rest[idx + "/api/tools/".len()..];
            let slug: String =
                after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
            if !slug.is_empty() {
                return Some(slug);
            }
        }
    }
    None
}

pub(crate) fn extract_rust_schema_hint(text: &str) -> Option<String> {
    let start = text.find("const SCHEMA_HINT: &str = r#\"")?;
    let after = &text[start + "const SCHEMA_HINT: &str = r#\"".len()..];
    let end = after.find("\"#")?;
    Some(after[..end].trim().to_owned())
}

/// Normalize a TS `export const REQUEST_SCHEMA_HINT = { ... } as const` into JSON text.
pub(crate) fn extract_ts_request_schema(text: &str) -> Option<String> {
    let marker = "export const REQUEST_SCHEMA_HINT";
    let start = text.find(marker)?;
    let after = &text[start + marker.len()..];
    let eq = after.find('=')?;
    let body = after[eq + 1..].trim_start();
    let object = take_braced(body)?;
    Some(ts_object_to_json(&object))
}

fn take_braced(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_string {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[..=i].to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

/// Quote bare keys, drop trailing commas, strip `_` from numbers, drop line comments.
fn ts_object_to_json(ts: &str) -> String {
    let mut out = String::with_capacity(ts.len());
    let mut chars = ts.chars().peekable();
    let mut in_string = false;
    let mut escape = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                while let Some(n) = chars.peek() {
                    if *n == '\n' {
                        break;
                    }
                    chars.next();
                }
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut ident = String::from(c);
                while chars.peek().is_some_and(|n| n.is_ascii_alphanumeric() || *n == '_') {
                    if let Some(ch) = chars.next() {
                        ident.push(ch);
                    }
                }
                let next_non_ws = chars.clone().find(|ch| !ch.is_whitespace());
                if next_non_ws == Some(':') {
                    out.push('"');
                    out.push_str(&ident);
                    out.push('"');
                } else {
                    out.push_str(&ident);
                }
            }
            c if c.is_ascii_digit() => {
                let mut num = String::from(c);
                while chars.peek().is_some_and(|n| {
                    n.is_ascii_digit()
                        || *n == '_'
                        || *n == '.'
                        || *n == 'e'
                        || *n == 'E'
                        || *n == '+'
                        || *n == '-'
                }) {
                    if let Some(ch) = chars.next()
                        && ch != '_'
                    {
                        num.push(ch);
                    }
                }
                out.push_str(&num);
            }
            ',' => {
                let next_non_ws = chars.clone().find(|ch| !ch.is_whitespace());
                if !matches!(next_non_ws, Some('}') | Some(']')) {
                    out.push(',');
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn parse_ts_hint_for_test(text: &str) -> Option<serde_json::Value> {
    let raw = extract_ts_request_schema(text)?;
    serde_json::from_str(&raw).ok()
}

#[cfg(test)]
pub(crate) fn parse_rust_hint_for_test(text: &str) -> Option<serde_json::Value> {
    let raw = extract_rust_schema_hint(text)?;
    serde_json::from_str(&raw).ok()
}
