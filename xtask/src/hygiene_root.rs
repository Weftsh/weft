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
    // Strip comments once over the whole file (string/char-aware, multi-line `/* */`), keep `\n`.
    let code = strip_rust_comments_preserving_newlines(&text);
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

/// Drop `//` and `/* */` comments; keep string/char literal contents and newlines for line numbers.
fn strip_rust_comments_preserving_newlines(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(b) = bytes.get(i).copied() else {
            break;
        };
        if skip_char_lit(bytes, &mut i, &mut out) {
            continue;
        }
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
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes.get(i).copied() == Some(b'/') && bytes.get(i + 1).copied() == Some(b'*') {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if bytes.get(i).copied() == Some(b'*') && bytes.get(i + 1).copied() == Some(b'/') {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                if bytes.get(i).copied() == Some(b'\n') {
                    out.push('\n');
                }
                i += 1;
            }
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
#[path = "hygiene_root_tests.rs"]
mod tests;
