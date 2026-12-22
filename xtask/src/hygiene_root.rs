//! Static gate for host-file collectors (PR #80 / decision 0212):
//! `bins/agent/src/hygiene_collect.rs` must parameterize probes by a root path (`collect_from`)
//! and must never hardcode absolute `/etc/…` paths (tests materialise lockdown files under a temp root).

use std::path::Path;

const COLLECT: &str = "bins/agent/src/hygiene_collect.rs";

/// Problems when the hygiene collector regresses to live-`/etc`-only reads.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(COLLECT)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{COLLECT}: {error}")],
    };
    let mut problems = Vec::new();
    if !text.contains("fn collect_from") {
        problems.push(format!(
            "{COLLECT}: missing `collect_from(root, …)`; parameterize host probes by root so tests can \
             materialise lockdown files (PR #80)"
        ));
    }
    for (number, line) in text.lines().enumerate() {
        if absolute_etc_literal(line) {
            problems.push(format!(
                "{COLLECT}:{}: hardcoded `/etc/…` path; join through the collector `root` (e.g. \
                 `root.join(\"etc/ssh/…\")`) so tests can override the host tree (PR #80)",
                number + 1
            ));
        }
    }
    problems
}

/// A non-comment, non-doc line that embeds an absolute `/etc/` string literal.
fn absolute_etc_literal(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with("///") || trimmed.starts_with("//!") {
        return false;
    }
    let code = strip_block_comment_markers(line_code(line));
    // Match "/etc/" or "/etc'" inside string literals; ignore Path::new("/") alone.
    code.contains("\"/etc/")
        || code.contains("'/etc/")
        || code.contains("\"/etc\"")
        || code.contains("'/etc'")
}

fn line_code(line: &str) -> &str {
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

fn strip_block_comment_markers(line: &str) -> String {
    // Single-line `/* … */` only; multi-line blocks are rare on path-literal lines.
    let mut out = String::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(b) = bytes.get(i).copied() else {
            break;
        };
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
#[path = "hygiene_root_tests.rs"]
mod tests;
