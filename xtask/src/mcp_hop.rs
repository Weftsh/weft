//! Static gates for MCP → internal HTTP bridging (PR #78 review):
//! 1. Keyless `Router::oneshot` hops must forward `x-forwarded-for` / `x-real-ip` / `user-agent`.
//! 2. MCP/API wrapper tests must assert on parsed error codes, not disjunctive `contains(…) || contains(…)`
//!    that can pass against `(internal)` fallback text.

use std::path::Path;

const MCP_HTTP: &str = "bins/control-plane/src/http/mcp_http.rs";

const FORWARD_HEADERS: [&str; 3] = ["x-forwarded-for", "x-real-ip", "user-agent"];

/// Error-code needles that must not appear together in a disjunctive `contains` assert.
const ERROR_CODES: [&str; 6] =
    ["rate_limited", "invalid_input", "internal", "(rate_limited)", "(invalid_input)", "(internal)"];

/// Problems in the MCP hop module and its neighbouring HTTP tests.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    problems.extend(oneshot_forwards_client_headers(root));
    for file in files.iter().filter(|f| error_assert_scan(f)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        problems.extend(disjunctive_error_contains(file, &text));
    }
    problems
}

fn oneshot_forwards_client_headers(root: &Path) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(MCP_HTTP)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{MCP_HTTP}: {error}")],
    };
    let code = strip_rust_comments_for_needles(&text);
    let mut problems = Vec::new();
    if !code.contains("oneshot") {
        problems.push(format!(
            "{MCP_HTTP}: missing Router::oneshot hop; keyless MCP tools must forward through the tools router"
        ));
    }
    for header in FORWARD_HEADERS {
        if !code.contains(header) {
            problems.push(format!(
                "{MCP_HTTP}: oneshot hop must forward `{header}` so keyless rate limits stay per client IP \
                 (PR #78)"
            ));
        }
    }
    problems
}

fn error_assert_scan(file: &str) -> bool {
    let under = file.starts_with("bins/control-plane/src/http/");
    under
        && (file.ends_with("_tests.rs") || file.ends_with("/tests.rs") || file.contains("mcp"))
        && file.ends_with(".rs")
}

/// Finds `contains("error_code") || contains(...)` (any operand order / wrap) in one statement.
pub(crate) fn disjunctive_error_contains(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    // Preserve newlines so statement start lines stay accurate; drop comments with string awareness.
    let code = strip_rust_comments_preserving_newlines(text);
    for (start_line, stmt) in statements(&code) {
        if is_disjunctive_error_contains(&stmt) {
            problems.push(format!(
                "{file}:{start_line}: assert on a parsed error code (e.g. `(rate_limited)` / `(invalid_input)`) alone; \
                 do not use disjunctive `contains(…) || contains(…)` that can pass against `(internal)` \
                 fallback text (PR #78)"
            ));
        }
    }
    problems
}

fn is_disjunctive_error_contains(stmt: &str) -> bool {
    stmt.contains("||") && count_contains(stmt) >= 2 && has_error_code_contains(stmt)
}

fn has_error_code_contains(code: &str) -> bool {
    ERROR_CODES.iter().any(|needle| {
        let patterned = format!("contains(\"{needle}\")");
        let patterned_single = format!("contains('{needle}')");
        code.contains(&patterned) || code.contains(&patterned_single)
    })
}

fn count_contains(code: &str) -> usize {
    code.match_indices("contains(").count()
}

/// Split `code` into statements on `;` outside strings/chars; each carries its 1-based start line.
fn statements(code: &str) -> Vec<(usize, String)> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut start_line = 1usize;
    let mut line = 1usize;
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let Some(c) = bytes.get(i).copied() else {
            break;
        };
        if c == b'\n' {
            line += 1;
        }
        match quote {
            Some(q) => {
                if c == b'\\' && matches!(q, b'"' | b'\'') {
                    i += 1;
                    if bytes.get(i).copied() == Some(b'\n') {
                        line += 1;
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b';' {
                    let stmt = String::from_utf8_lossy(bytes.get(start..=i).unwrap_or_default()).into_owned();
                    if stmt.chars().any(|ch| !ch.is_whitespace()) {
                        out.push((start_line, stmt));
                    }
                    start = i + 1;
                    start_line = if bytes.get(i + 1).copied() == Some(b'\n') { line + 1 } else { line };
                }
            }
        }
        i += 1;
    }
    if start < bytes.len() {
        let stmt = String::from_utf8_lossy(bytes.get(start..).unwrap_or_default()).into_owned();
        if stmt.chars().any(|ch| !ch.is_whitespace()) {
            out.push((start_line, stmt));
        }
    }
    out
}

/// Drops `//` and `/* */` comments; keeps string/char literal contents and newlines.
fn strip_rust_comments_for_needles(text: &str) -> String {
    strip_rust_comments_preserving_newlines(text)
}

fn strip_rust_comments_preserving_newlines(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(b) = bytes.get(i).copied() else {
            break;
        };
        // Char literals (`'/'`, `b'/'`, `'"'`) before comment checks.
        if skip_char_lit(bytes, &mut i, &mut out) {
            continue;
        }
        // String / byte-string / raw-string: keep contents (headers live here).
        if take_string_literal(bytes, &mut i, &mut out) {
            continue;
        }
        if b == b'/' && bytes.get(i + 1).copied() == Some(b'/') {
            i += 2;
            while bytes.get(i).copied().is_some_and(|c| c != b'\n') {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1).copied() == Some(b'*') {
            i += 2;
            while i + 1 < bytes.len()
                && !(bytes.get(i).copied() == Some(b'*') && bytes.get(i + 1).copied() == Some(b'/'))
            {
                if bytes.get(i).copied() == Some(b'\n') {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

fn skip_char_lit(bytes: &[u8], i: &mut usize, out: &mut String) -> bool {
    let mut j = *i;
    if bytes.get(j).copied() == Some(b'b') {
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'\'') {
        return false;
    }
    let after = j + 1;
    let Some(&n0) = bytes.get(after) else {
        return false;
    };
    // Lifetime `'foo` — not a char lit; leave for the main loop.
    if (n0.is_ascii_alphabetic() || n0 == b'_') && bytes.get(after + 1).copied() != Some(b'\'') {
        return false;
    }
    while *i < after {
        if let Some(c) = bytes.get(*i).copied() {
            out.push(c as char);
        }
        *i += 1;
    }
    out.push('\'');
    *i = after;
    if bytes.get(*i).copied() == Some(b'\\') {
        out.push('\\');
        *i += 1;
        if let Some(next) = bytes.get(*i).copied() {
            out.push(next as char);
            *i += 1;
        }
    } else if let Some(next) = bytes.get(*i).copied() {
        out.push(next as char);
        *i += 1;
    }
    if bytes.get(*i).copied() == Some(b'\'') {
        out.push('\'');
        *i += 1;
    }
    true
}

fn take_string_literal(bytes: &[u8], i: &mut usize, out: &mut String) -> bool {
    let mut j = *i;
    if bytes.get(j).copied() == Some(b'b') {
        j += 1;
    }
    // Raw strings `r"…"`, `r#"…"#"`, `br#"…"#"`.
    if bytes.get(j).copied() == Some(b'r') {
        let mut k = j + 1;
        let mut hashes = 0usize;
        while bytes.get(k).copied() == Some(b'#') {
            hashes += 1;
            k += 1;
        }
        if bytes.get(k).copied() == Some(b'"') {
            while *i <= k {
                if let Some(c) = bytes.get(*i).copied() {
                    out.push(c as char);
                }
                *i += 1;
            }
            while *i < bytes.len() {
                let c = bytes.get(*i).copied();
                if c == Some(b'"') {
                    let mut ok = true;
                    for h in 0..hashes {
                        if bytes.get(*i + 1 + h).copied() != Some(b'#') {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        out.push('"');
                        *i += 1;
                        for _ in 0..hashes {
                            out.push('#');
                            *i += 1;
                        }
                        return true;
                    }
                }
                if let Some(c) = c {
                    out.push(c as char);
                }
                *i += 1;
            }
            return true;
        }
    }
    // Normal `"…"` / `b"…"`.
    let mut k = *i;
    if bytes.get(k).copied() == Some(b'b') && bytes.get(k + 1).copied() == Some(b'"') {
        out.push('b');
        k += 1;
    }
    if bytes.get(k).copied() != Some(b'"') {
        return false;
    }
    while *i <= k {
        if let Some(c) = bytes.get(*i).copied() {
            out.push(c as char);
        }
        *i += 1;
    }
    while *i < bytes.len() {
        let Some(c) = bytes.get(*i).copied() else {
            break;
        };
        out.push(c as char);
        *i += 1;
        if c == b'\\' {
            if let Some(next) = bytes.get(*i).copied() {
                out.push(next as char);
                *i += 1;
            }
            continue;
        }
        if c == b'"' {
            return true;
        }
    }
    true
}

#[cfg(test)]
#[path = "mcp_hop_tests.rs"]
mod tests;
