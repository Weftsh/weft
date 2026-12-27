//! Fenced `sh`/`bash` in `docs/e2e/*.md` must not pass a project's bare host to a network command.
//! Since decision 0195 a free address holds its scope; `host` (and `r`, which asks it) resolve the bare form
//! (`docs/e2e/stack.md`). Hand-fixed twice (#1556, #1573) with no check in the machine.

use std::path::Path;

use crate::e2e_fences::{self, FLOWS};
use crate::tool_hosts::ALLOWED_LABELS;

/// Made-up or otherwise intentional bare names that stay as written.
const ALLOWED_HOSTS: &[(&str, &str)] = &[
    // Flow 162 plants a cookie on a sibling host that is no project.
    ("evil.preview.weft.localhost", "flow 162: made-up sibling host, not a project"),
];

/// A line whose shell comment begins with this is left alone; the rest of the comment is the reason.
const BARE_OK: &str = "weft-bare-host:";

const FREE: &str = ".weft.localhost";
const PREVIEW: &str = ".preview.weft.localhost";

/// Problems in `docs/e2e/*.md` fenced shell: a bare project host passed to a command without `host` / `r`.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let files = match e2e_fences::flow_files(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("{FLOWS}: cannot read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let file = rel.display().to_string();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("{file}: cannot read: {error}"));
                continue;
            }
        };
        problems.extend(problems_in(&file, &text));
    }
    problems
}

/// Problems for one file's Markdown (used by the gate and unit tests).
pub(crate) fn problems_in(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (number, line) in e2e_fences::shell_lines(text) {
        for host in bare_hosts(line) {
            if allowed_host(&host) {
                continue;
            }
            problems.push(format!(
                "{file}:{number}: bare project host `{host}` in a shell command: take it from \
                 `$(host {host})` or `H=$(host {host})` then `$H` (decision 0195, docs/e2e/stack.md), or end \
                 the line with `# {BARE_OK} <why>` when it is meant as written"
            ));
        }
    }
    problems
}

fn allowed_host(host: &str) -> bool {
    ALLOWED_HOSTS.iter().any(|(name, _)| *name == host)
}

/// Bare project hosts on a shell line that are not resolved by `host` / `r`, not wildcards, and not marked.
fn bare_hosts(line: &str) -> Vec<String> {
    let (code, comment) = e2e_fences::split_comment(line);
    if comment.trim_start().starts_with(BARE_OK) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (start, host) in hosts_in(code) {
        if resolved(code, start) {
            continue;
        }
        found.push(host);
    }
    found.sort();
    found.dedup();
    found
}

/// Each bare production or preview host on `code`, with its byte offset.
fn hosts_in(code: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let lower = code.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower.get(from..).and_then(|rest| rest.find(FREE)) {
        let end = from + at;
        if end >= PREVIEW.len() - FREE.len()
            && lower.get(end - (PREVIEW.len() - FREE.len())..end) == Some(".preview")
        {
            from = end + FREE.len();
            continue;
        }
        if let Some((start, host)) = production_at(code, &lower, end) {
            found.push((start, host));
        }
        from = end + FREE.len();
    }
    from = 0;
    while let Some(at) = lower.get(from..).and_then(|rest| rest.find(PREVIEW)) {
        let end = from + at;
        if let Some((start, host)) = preview_at(code, &lower, end) {
            found.push((start, host));
        }
        from = end + PREVIEW.len();
    }
    found
}

fn production_at(code: &str, lower: &str, end: usize) -> Option<(usize, String)> {
    let start = label_start(lower, end);
    let label = lower.get(start..end)?;
    if !is_bare_production(label) {
        return None;
    }
    Some((start, format!("{}{}{FREE}", dollar(code, start), code.get(start..end)?)))
}

fn preview_at(code: &str, lower: &str, end: usize) -> Option<(usize, String)> {
    let start = label_start(lower, end);
    let label = lower.get(start..end)?;
    if !is_bare_preview(label) {
        return None;
    }
    Some((start, format!("{}{}{PREVIEW}", dollar(code, start), code.get(start..end)?)))
}

/// The `$` of a label that begins with a variable, so that the fix an error names keeps it.
fn dollar(code: &str, start: usize) -> &'static str {
    if code.get(..start).is_some_and(|before| before.ends_with('$')) { "$" } else { "" }
}

fn label_start(lower: &str, end: usize) -> usize {
    let start =
        lower.get(..end).and_then(|before| before.rfind(|c: char| !label_char(c))).map_or(0, |i| i + 1);
    // `${X:-shop.weft.localhost}`: that hyphen is the shell's.
    let falls_back = lower.get(..=start).is_some_and(|before| before.ends_with(":-"));
    if falls_back { start + 1 } else { start }
}

fn label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '*'
}

fn is_bare_production(label: &str) -> bool {
    // Do not treat a trailing `-<8 alnum>` as a scope: `shop-checkout` and `my-frontend` are
    // legal project names, and a literal scoped address needs `# weft-bare-host:` if intentional.
    if label.is_empty() || label.contains('*') || label.contains("--") || ALLOWED_LABELS.contains(&label) {
        return false;
    }
    let mut chars = label.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !label.ends_with('-')
}

fn is_bare_preview(label: &str) -> bool {
    if label.is_empty() || label.contains('*') {
        return false;
    }
    let Some((branch, project)) = label.split_once("--") else {
        return false;
    };
    !branch.is_empty() && !project.is_empty()
}

/// Whether the host at `start` is the argument of `$(host …)`, `host …`, or `r …`.
fn resolved(code: &str, start: usize) -> bool {
    let before = strip_shell_var(code.get(..start).unwrap_or(""));
    if before.ends_with("$(host ") || before.ends_with("$(host\t") {
        return true;
    }
    let trimmed = before.trim_end_matches([' ', '\t']);
    let unquoted = trimmed.trim_end_matches(['\'', '"']);
    command_takes(before, "host")
        || command_takes(before, "r")
        || command_takes(unquoted, "host")
        || command_takes(unquoted, "r")
}

/// `$name`, `${name}` or `${name:-` before the host, after host/r: dropped, so the command is seen.
fn strip_shell_var(before: &str) -> &str {
    let before = before.trim_end_matches([' ', '\t', '"', '\'']);
    if let Some((command, name)) = before.strip_suffix(":-").and_then(|rest| rest.rsplit_once("${"))
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return command;
    }
    before.strip_suffix("${").or_else(|| before.strip_suffix('$')).unwrap_or(before)
}

fn command_takes(before: &str, cmd: &str) -> bool {
    let before = before.trim_end_matches([' ', '\t']);
    let Some(prefix) = before.strip_suffix(cmd) else {
        return false;
    };
    prefix.is_empty()
        || prefix.ends_with(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | '`' | '\n'))
}

#[cfg(test)]
#[path = "e2e_hosts_tests.rs"]
mod tests;
