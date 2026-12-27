//! Fenced `sh`/`bash` in `docs/e2e/*.md` must not pass a project's bare host to a network command.
//! Since decision 0195 a free address holds its scope; `host` (and `r`, which asks it) resolve the bare form
//! (`docs/e2e/stack.md`). Hand-fixed twice (#1556, #1573) with no check in the machine.

use std::path::{Path, PathBuf};

const FLOWS: &str = "docs/e2e";

/// Made-up or otherwise intentional bare names that stay as written.
const ALLOWED_HOSTS: &[(&str, &str)] = &[
    // Flow 162 plants a cookie on a sibling host that is no project.
    ("evil.preview.weft.localhost", "flow 162: made-up sibling host, not a project"),
];

/// Flows that start their own control plane (not `up.sh`'s), where `tools/e2e/env.sh`'s `host` does not apply.
/// Left out of #1554 on purpose; each entry names why.
const ALLOWED_FILES: &[(&str, &str)] = &[
    ("docs/e2e/60-an-apps-port-taken-by-another-program.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/61-an-offline-server-is-told-once.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/62-a-next-js-app.md", "own control plane on :4790 (#1554)"),
    (
        "docs/e2e/63-an-apps-port-is-closed-to-everyone-but-its-server.md",
        "own control plane on :4790 (#1554)",
    ),
    ("docs/e2e/64-an-app-built-from-its-dockerfile.md", "own control plane on :4790 (#1554)"),
    (
        "docs/e2e/65-apps-held-to-their-limits-by-an-agent-that-is-not.md",
        "own control plane on :4790 (#1554)",
    ),
    (
        "docs/e2e/68-advanced-closed-until-it-is-wanted.md",
        "dashboard stack with its own router, no env.sh host (#1554)",
    ),
    ("docs/e2e/70-writes-to-local-disk.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/71-a-one-off-command.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/74-edge-mode.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/82-crons-that-run-a-command.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/83-deploy-from-a-folder.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/84-which-apps-run.md", "own control plane on :4790 (#1554)"),
    ("docs/e2e/96-apps-and-builds-under-gvisor.md", "second block: own control plane on :4790 (#1554)"),
    ("docs/e2e/186-one-app-cannot-fill-its-servers-disk.md", "agent-only setup, no env.sh host (#1554)"),
    ("docs/e2e/189-productions-own-key-rotated-alone.md", "own control plane, no env.sh host (#1554)"),
    (
        "docs/e2e/190-productions-key-rotated-from-the-dashboard.md",
        "own control plane, no env.sh host (#1554)",
    ),
    (
        "docs/e2e/191-a-jobs-delivery-sent-again-when-the-app-closes.md",
        "own control plane, no env.sh host (#1554)",
    ),
    (
        "docs/e2e/192-what-a-container-may-not-ask-the-kernel-for.md",
        "own control plane, no env.sh host (#1554)",
    ),
];

/// A line whose shell comment begins with this is left alone; the rest of the comment is the reason.
const BARE_OK: &str = "weft-bare-host:";

const FREE: &str = ".weft.localhost";
const PREVIEW: &str = ".preview.weft.localhost";

/// Problems in `docs/e2e/*.md` fenced shell: a bare project host passed to a command without `host` / `r`.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let files = match flow_files(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("{FLOWS}: cannot read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let file = rel.display().to_string();
        if allowed_file(&file) {
            continue;
        }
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
    for (number, line) in shell_lines(text) {
        for host in bare_hosts(line) {
            if allowed_host(&host) {
                continue;
            }
            problems.push(format!(
                "{file}:{number}: bare project host `{host}` in a shell command: take it from \
                 `$(host {host})` or `H=$(host {host})` then `$H` (decision 0195, docs/e2e/stack.md)"
            ));
        }
    }
    problems
}

fn flow_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let dir = root.join(FLOWS);
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn allowed_file(file: &str) -> bool {
    ALLOWED_FILES.iter().any(|(path, _)| *path == file)
}

fn allowed_host(host: &str) -> bool {
    ALLOWED_HOSTS.iter().any(|(name, _)| *name == host)
}

/// 1-based line numbers and the code of each line inside a fenced `sh` or `bash` block.
fn shell_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut in_shell = false;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = line.trim();
        if !in_shell {
            if trimmed == "```sh" || trimmed == "```bash" {
                in_shell = true;
            }
            continue;
        }
        if trimmed == "```" {
            in_shell = false;
            continue;
        }
        out.push((number, line));
    }
    out
}

/// Bare project hosts on a shell line that are not resolved by `host` / `r`, not wildcards, and not marked.
fn bare_hosts(line: &str) -> Vec<String> {
    let (code, comment) = split_comment(line);
    if comment.trim_start().starts_with(BARE_OK) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (start, host) in hosts_in(code) {
        if resolved(code, start, &host) {
            continue;
        }
        found.push(host);
    }
    found.sort();
    found.dedup();
    found
}

/// Code before an unquoted `#`, and the comment after it (without the `#`).
fn split_comment(line: &str) -> (&str, &str) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' && (q == b'"' || q == b'\'') && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == b'\'' || c == b'"' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'#' {
            return (&line[..i], &line[i + 1..]);
        }
        i += 1;
    }
    (line, "")
}

/// Each bare production or preview host on `code`, with its byte offset.
fn hosts_in(code: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let lower = code.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(FREE) {
        let end = from + at;
        if end >= PREVIEW.len() - FREE.len() && lower[end - (PREVIEW.len() - FREE.len())..end] == *".preview"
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
    while let Some(at) = lower[from..].find(PREVIEW) {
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
    let label = &lower[start..end];
    if !is_bare_production(label) {
        return None;
    }
    Some((start, format!("{}{FREE}", &code[start..end])))
}

fn preview_at(code: &str, lower: &str, end: usize) -> Option<(usize, String)> {
    let start = label_start(lower, end);
    let label = &lower[start..end];
    if !is_bare_preview(label) {
        return None;
    }
    Some((start, format!("{}{PREVIEW}", &code[start..end])))
}

fn label_start(lower: &str, end: usize) -> usize {
    lower[..end].rfind(|c: char| !label_char(c)).map_or(0, |i| i + 1)
}

fn label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '*'
}

fn is_bare_production(label: &str) -> bool {
    if label.is_empty() || label.contains('*') || label.starts_with('$') || label.contains("--") {
        return false;
    }
    if split_scope(label).is_some() {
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
    if branch.is_empty() || project.is_empty() {
        return false;
    }
    split_scope(project).is_none()
}

fn split_scope(label: &str) -> Option<(&str, &str)> {
    let (project, scope) = label.rsplit_once('-')?;
    if scope.len() == 8
        && scope.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && !project.is_empty()
    {
        Some((project, scope))
    } else {
        None
    }
}

/// Whether the host at `start` is the argument of `$(host …)`, `host …`, or `r …`.
fn resolved(code: &str, start: usize, _host: &str) -> bool {
    let before = &code[..start];
    if before.ends_with("$(host ") || before.ends_with("$(host\t") {
        return true;
    }
    // Rare: `host 'HOST'` / `host "HOST"`.
    let trimmed = before.trim_end_matches([' ', '\t']);
    let unquoted = trimmed.trim_end_matches(['\'', '"']);
    command_takes(before, "host")
        || command_takes(before, "r")
        || command_takes(unquoted, "host")
        || command_takes(unquoted, "r")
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
