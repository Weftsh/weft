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

/// Finds `contains("error_code") || contains(...)` (and the reverse) in assert expressions.
pub(crate) fn disjunctive_error_contains(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let Some(raw) = lines.get(i).copied() else {
            break;
        };
        let code = line_without_line_comment(raw);
        if !code.contains("contains(") || !has_error_code_contains(code) {
            i += 1;
            continue;
        }
        let same_line = code.contains("||") && count_contains(code) >= 2;
        let wrapped = !same_line
            && lines.iter().skip(i + 1).take(3).any(|line| {
                let next = line_without_line_comment(line).trim_start();
                next.starts_with("||") && next.contains("contains(")
            });
        if same_line || wrapped {
            problems.push(format!(
                "{file}:{}: assert on a parsed error code (e.g. `(rate_limited)` / `(invalid_input)`) alone; \
                 do not use disjunctive `contains(…) || contains(…)` that can pass against `(internal)` \
                 fallback text (PR #78)",
                i + 1
            ));
        }
        i += 1;
    }
    problems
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

fn line_without_line_comment(line: &str) -> &str {
    let mut from = 0;
    while let Some(at) = line.get(from..).and_then(|rest| rest.find("//")) {
        let at = from + at;
        if line.get(..at).is_some_and(|before| before.ends_with(':')) {
            from = at + 2;
            continue;
        }
        return line.get(..at).unwrap_or(line);
    }
    line
}

/// Drops `//` and `/* */` comments so header needles are only matched in real code. String
/// literals that name the headers stay — they are the signal this gate wants.
fn strip_rust_comments_for_needles(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(b) = bytes.get(i).copied() else {
            break;
        };
        if b == b'/' && bytes.get(i + 1).copied() == Some(b'/') {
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

#[cfg(test)]
#[path = "mcp_hop_tests.rs"]
mod tests;
