//! Static gate for host-file collectors (PR #80 / decision 0212):
//! `bins/agent/src/hygiene_collect.rs` must parameterize probes by a root path (`collect_from`)
//! and must never hardcode absolute `/etc/…` paths (tests materialise lockdown files under a temp root).

use std::path::Path;

use crate::scan::strip_comments_preserving_newlines;

const COLLECT: &str = "bins/agent/src/hygiene_collect.rs";

/// Problems when the hygiene collector regresses to live-`/etc`-only reads.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(COLLECT)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{COLLECT}: {error}")],
    };
    let mut problems = Vec::new();
    let code = strip_comments_preserving_newlines(&text);
    // Require a real `fn collect_from` in code — a commented-out name must not satisfy the gate.
    if !code.contains("fn collect_from") {
        problems.push(format!(
            "{COLLECT}: missing `collect_from(root, …)`; parameterize host probes by root so tests can \
             materialise lockdown files (PR #80)"
        ));
    }
    for (number, line) in code.lines().enumerate() {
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

/// A line of code (comments already removed) that embeds an absolute `/etc/` string literal.
fn absolute_etc_literal(line: &str) -> bool {
    line.contains("\"/etc/")
        || line.contains("'/etc/")
        || line.contains("\"/etc\"")
        || line.contains("'/etc'")
}

#[cfg(test)]
#[path = "hygiene_root_tests.rs"]
mod tests;
