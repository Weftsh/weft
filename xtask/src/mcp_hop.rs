//! Static gates for MCP → internal HTTP bridging (PR #78 review):
//! 1. A keyless `Router::oneshot` hop hands on whose call it is as a `Visitor`, and in no header: anyone may send
//!    `x-forwarded-for`, so a rate kept by it is kept by what a caller says (decision 0211). It passes on their
//!    `user-agent`.
//! 2. MCP/API wrapper tests must assert on parsed error codes, not disjunctive `contains(…) || contains(…)`
//!    that can pass against `(internal)` fallback text.

use std::path::Path;

use crate::scan::{blank_literals, split_rust_statements, strip_comments_preserving_newlines};

const MCP_HTTP: &str = "bins/control-plane/src/http/mcp_http.rs";

/// The headers that say whose request it is, which no hop writes or reads.
const WHOSE: [&str; 4] = ["x-forwarded-for", "x-real-ip", "FORWARDED", "forwarded"];

/// Error-code needles that must not appear together in a disjunctive `contains` assert.
const ERROR_CODES: [&str; 6] =
    ["rate_limited", "invalid_input", "internal", "(rate_limited)", "(invalid_input)", "(internal)"];

/// Problems in the MCP hop module and its neighbouring HTTP tests.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    problems.extend(oneshot_hands_on_the_visitor(root));
    for file in files.iter().filter(|f| error_assert_scan(f)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        problems.extend(disjunctive_error_contains(file, &text));
    }
    problems
}

fn oneshot_hands_on_the_visitor(root: &Path) -> Vec<String> {
    match std::fs::read_to_string(root.join(MCP_HTTP)) {
        Ok(text) => hop(&text),
        Err(error) => vec![format!("{MCP_HTTP}: {error}")],
    }
}

fn hop(text: &str) -> Vec<String> {
    let code = strip_comments_preserving_newlines(text);
    let mut problems = Vec::new();
    if !code.contains("oneshot") {
        problems.push(format!(
            "{MCP_HTTP}: missing Router::oneshot hop; keyless MCP tools must forward through the tools router"
        ));
    }
    if !code.contains(".extension(visitor)") {
        problems.push(format!(
            "{MCP_HTTP}: oneshot hop must hand on whose call it is (`.extension(visitor)`), or every MCP caller shares \
             one rate"
        ));
    }
    if !["header::USER_AGENT", "\"user-agent\""].iter().any(|name| code.contains(name)) {
        problems.push(format!("{MCP_HTTP}: oneshot hop must pass on the caller's `user-agent`"));
    }
    for header in WHOSE
        .iter()
        .filter(|header| code.contains(&format!("{header}\"")) || code.contains(&format!("header::{header}")))
    {
        problems.push(format!(
            "{MCP_HTTP}: `{header}` says whose call it is, and anyone may send it: ask `visitors.rs`, and hand on the \
             `Visitor` it names (decision 0211)"
        ));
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
    let code = strip_comments_preserving_newlines(text);
    for (start_line, stmt) in split_rust_statements(&code) {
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
    let either = |code: &str| code.contains("||") && count_contains(code) >= 2;
    // The error code is in a string, but an assert that a string quotes is none.
    either(stmt) && has_error_code_contains(stmt) && either(&blank_literals(stmt))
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

#[cfg(test)]
#[path = "mcp_hop_tests.rs"]
mod tests;
