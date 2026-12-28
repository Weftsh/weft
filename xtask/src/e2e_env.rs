//! Fenced `sh`/`bash` in `docs/e2e/*.md` that asks `host` must load `tools/e2e/env.sh` first.
//! `host` is defined only there; fences that called it without the load left `$H` empty and the
//! router answered 400 (#1573 review, #1581). `$W` and `r` are the stack's standing vocabulary once
//! env.sh is loaded (`docs/e2e/stack.md`); this gate covers `host` alone, the hole that recurred.

use std::path::Path;

use crate::e2e_fences::{self, FLOWS};

/// A line whose shell comment begins with this skips the load requirement; the rest is the reason.
const ENV_OK: &str = "weft-env:";

const ENV_SH: &str = "tools/e2e/env.sh";

/// A load of env.sh or a call of `host`, with its byte offset in the code of the line.
enum Event {
    Load,
    Host(&'static str),
}

/// Problems in `docs/e2e/*.md` fenced shell: `host` asked before any load of env.sh.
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
    let mut env_loaded = false;
    for (number, line) in e2e_fences::shell_lines(text) {
        let (code, comment) = e2e_fences::split_comment(line);
        if comment.trim_start().starts_with(ENV_OK) {
            env_loaded = true;
        }
        for (_at, event) in events_in(code) {
            match event {
                Event::Load => env_loaded = true,
                Event::Host(form) if !env_loaded => {
                    problems.push(format!(
                        "{file}:{number}: `{form}` needs `host` from {ENV_SH}: add `source {ENV_SH}` \
                         at the top of this block (or earlier in this file), or mark the line \
                         `# {ENV_OK} <reason>` when this fence continues another flow's shell"
                    ));
                    break;
                }
                Event::Host(_) => {}
            }
        }
    }
    problems
}

/// Load and `host` events on `code`, in byte order (so `source …; host` loads first).
/// Quoted text is skipped, except command substitution inside double quotes (`"$(host …)"`,
/// `` "`host …`" ``).
fn events_in(code: &str) -> Vec<(usize, Event)> {
    let mut events = Vec::new();
    let bytes = code.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if !code.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let Some(c) = bytes.get(i).copied() else {
            break;
        };
        if c == b'\\' && quote != Some(b'\'') {
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
                i += 1;
                continue;
            }
            // Double-quoted command substitution still runs (`$(…)` and backticks).
            if q == b'"' {
                if let Some((at, form, next)) = dollar_host_at(code, i) {
                    events.push((at, Event::Host(form)));
                    i = next;
                    continue;
                }
                if let Some((at, form, next)) = backtick_host_at(code, i) {
                    events.push((at, Event::Host(form)));
                    i = next;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        if c == b'\'' || c == b'"' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if e2e_fences::at_command(code, i) {
            if let Some(end) = source_env_end(code, i) {
                events.push((i, Event::Load));
                i = end;
                continue;
            }
            if is_host_word(code, i) {
                events.push((i, Event::Host("host …")));
                i += "host".len();
                continue;
            }
        }
        if let Some((at, form, next)) = dollar_host_at(code, i) {
            events.push((at, Event::Host(form)));
            i = next;
            continue;
        }
        if let Some((at, form, next)) = backtick_host_at(code, i) {
            events.push((at, Event::Host(form)));
            i = next;
            continue;
        }
        i += 1;
    }
    events.sort_by_key(|(at, _)| *at);
    events
}

fn dollar_host_at(code: &str, i: usize) -> Option<(usize, &'static str, usize)> {
    if !code.get(i..).is_some_and(|rest| rest.starts_with("$(")) {
        return None;
    }
    let start = i + 2;
    let after = code.get(start..).unwrap_or("").trim_start();
    let host_at = start + (code.get(start..).unwrap_or("").len() - after.len());
    if is_host_word(code, host_at) { Some((host_at, "$(host …)", host_at + "host".len())) } else { None }
}

fn backtick_host_at(code: &str, i: usize) -> Option<(usize, &'static str, usize)> {
    if code.as_bytes().get(i) != Some(&b'`') {
        return None;
    }
    let start = i + 1;
    let after = code.get(start..).unwrap_or("").trim_start();
    let host_at = start + (code.get(start..).unwrap_or("").len() - after.len());
    if is_host_word(code, host_at) { Some((host_at, "`host …`", host_at + "host".len())) } else { None }
}

/// If `code[i..]` is `source`/`.` of a path ending in env.sh, the index just past that path
/// (and any glued `;` / `&&` / `||` that followed it).
fn source_env_end(code: &str, i: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    if matches_source_dot(code, i) {
        return path_after_source(code, i + 1);
    }
    if code.get(i..).is_some_and(|rest| rest.starts_with("source"))
        && bytes.get(i + "source".len()).is_some_and(|c| c.is_ascii_whitespace())
    {
        return path_after_source(code, i + "source".len());
    }
    None
}

fn path_after_source(code: &str, after_cmd: usize) -> Option<usize> {
    let rest = code.get(after_cmd..)?;
    let trimmed = rest.trim_start();
    let pad = rest.len() - trimmed.len();
    let (path, span) = path_token(trimmed)?;
    if path.ends_with(ENV_SH) { Some(after_cmd + pad + span) } else { None }
}

fn matches_source_dot(code: &str, i: usize) -> bool {
    let bytes = code.as_bytes();
    if bytes.get(i) != Some(&b'.') {
        return false;
    }
    bytes.get(i + 1).is_some_and(|c| c.is_ascii_whitespace())
}

/// First path of `after` (already left-trimmed): the path string and how many bytes of `after`
/// it and any glued trailing `;|&)` consumed. Handles `"…"`, `'…'`, and `env.sh;H=…` / `env.sh&&…`.
fn path_token(after: &str) -> Option<(&str, usize)> {
    let bytes = after.as_bytes();
    let first = bytes.first().copied()?;
    if first == b'"' || first == b'\'' {
        let close = after.get(1..)?.find(first as char)? + 1;
        let path = after.get(1..close)?;
        let mut end = close + 1;
        end += trailing_separators(&after[end..]);
        return (!path.is_empty()).then_some((path, end));
    }
    let end =
        after.find(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | ')')).unwrap_or(after.len());
    let path = after.get(..end)?;
    let mut span = end;
    span += trailing_separators(&after[span..]);
    (!path.is_empty()).then_some((path, span))
}

fn trailing_separators(rest: &str) -> usize {
    rest.bytes().take_while(|c| matches!(c, b';' | b'&' | b'|' | b')')).count()
}

/// Whether `code[at..]` begins with the word `host` (not `--host`, not `hostname`).
fn is_host_word(code: &str, at: usize) -> bool {
    let rest = code.get(at..).unwrap_or("");
    if !rest.starts_with("host") {
        return false;
    }
    let after = rest.as_bytes().get(4).copied();
    if after.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
        return false;
    }
    if at > 0 && code.as_bytes().get(at - 1) == Some(&b'-') {
        return false;
    }
    matches!(after, None | Some(b' ' | b'\t' | b'\n' | b'('))
}

#[cfg(test)]
#[path = "e2e_env_tests.rs"]
mod tests;
