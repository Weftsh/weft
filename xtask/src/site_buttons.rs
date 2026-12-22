//! Static gate (WEF-84): every `<button` in `web/site` must carry a design-system class
//! (`.btn` / `.btn-*` / `.cta` / `.button-quiet`). Raw UA buttons fail Playwright guardrails;
//! this catches them at `cargo xtask check` before the browser run.

use std::path::Path;

/// Class tokens that remove the browser's ButtonFace look (see `web/site/src/styles/buttons.css`).
const ALLOWED: &[&str] =
    &["btn", "btn-primary", "btn-secondary", "btn-ghost", "btn-link", "btn-danger", "cta", "button-quiet"];

/// Finds bare `<button` tags in marketing-site Astro sources.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|f| scanned(f)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        for (line, why) in problems_in(&text) {
            problems.push(format!(
                "{file}:{line}: <button> needs a design-system class ({why}); use `.btn` / `.btn-primary` \
                 (or `.cta`) / `.btn-secondary` (or `.button-quiet`) / `.btn-ghost` / `.btn-link` / \
                 `.btn-danger` from web/site/src/styles/buttons.css (WEF-84)"
            ));
        }
    }
    problems
}

fn scanned(file: &str) -> bool {
    file.starts_with("web/site/") && file.ends_with(".astro")
}

/// Line numbers (1-based) and short reasons for each bare button in `text`.
pub(crate) fn problems_in(text: &str) -> Vec<(usize, &'static str)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    // Leading blank lines (raw strings often start with `\n`), then Astro frontmatter (`---` … `---`).
    while matches!(bytes.get(i).copied(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        if bytes.get(i).copied() == Some(b'\n') {
            line += 1;
        }
        i += 1;
    }
    if bytes.get(i..).is_some_and(|rest| rest.starts_with(b"---")) {
        i += 3;
        while i + 2 < bytes.len() {
            if bytes.get(i).copied() == Some(b'\n') {
                line += 1;
            }
            if bytes.get(i..i + 3) == Some(b"---") {
                i += 3;
                break;
            }
            i += 1;
        }
    }
    while i < bytes.len() {
        if bytes.get(i).copied() == Some(b'\n') {
            line += 1;
            i += 1;
            continue;
        }
        if skip_html_comment(bytes, &mut i, &mut line) {
            continue;
        }
        if starts_button(bytes, i) {
            let start_line = line;
            let tag = read_open_tag(bytes, &mut i, &mut line);
            if let Some(why) = button_problem(&tag) {
                out.push((start_line, why));
            }
            continue;
        }
        i += 1;
    }
    out
}

fn starts_button(bytes: &[u8], i: usize) -> bool {
    let Some(tag) = bytes.get(i..i + 7) else {
        return false;
    };
    tag.eq_ignore_ascii_case(b"<button")
        && bytes.get(i + 7).is_none_or(|c| c.is_ascii_whitespace() || *c == b'>' || *c == b'/')
}

fn skip_html_comment(bytes: &[u8], i: &mut usize, line: &mut usize) -> bool {
    if !bytes.get(*i..).is_some_and(|rest| rest.starts_with(b"<!--")) {
        return false;
    }
    *i += 4;
    while *i + 2 < bytes.len() {
        if bytes.get(*i).copied() == Some(b'\n') {
            *line += 1;
        }
        if bytes.get(*i..*i + 3) == Some(b"-->") {
            *i += 3;
            return true;
        }
        *i += 1;
    }
    *i = bytes.len();
    true
}

/// Reads from the current `<` through the matching `>`, honouring quotes (and escapes inside them).
fn read_open_tag(bytes: &[u8], i: &mut usize, line: &mut usize) -> String {
    let start = *i;
    *i += 1; // '<'
    let mut quote: Option<u8> = None;
    while *i < bytes.len() {
        let Some(c) = bytes.get(*i).copied() else {
            break;
        };
        if c == b'\n' {
            *line += 1;
        }
        match quote {
            Some(q) => {
                if c == b'\\' && matches!(q, b'"' | b'\'') {
                    *i += 1; // skip escaped byte when present
                    if bytes.get(*i).copied() == Some(b'\n') {
                        *line += 1;
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b'>' {
                    *i += 1;
                    break;
                }
            }
        }
        *i += 1;
    }
    let end = (*i).min(bytes.len());
    String::from_utf8_lossy(bytes.get(start..end).unwrap_or_default()).into_owned()
}

fn button_problem(tag: &str) -> Option<&'static str> {
    let lower = tag.to_ascii_lowercase();
    let Some(class) = class_attr(&lower) else {
        return Some("missing class=");
    };
    let has_allowed = class.split_whitespace().any(|token| ALLOWED.contains(&token));
    if has_allowed { None } else { Some("class has no .btn / .cta / .button-quiet token") }
}

/// Value of `class="…"` / `class='…'` / `class={…}` (Astro expression: require a quoted token inside).
fn class_attr(lower_tag: &str) -> Option<String> {
    let rest = lower_tag.split_once("class")?.1.trim_start();
    if let Some(rest) = rest.strip_prefix('=') {
        let rest = rest.trim_start();
        return match rest.as_bytes().first().copied() {
            Some(b'"') => Some(until_quote(&rest[1..], '"')),
            Some(b'\'') => Some(until_quote(&rest[1..], '\'')),
            Some(b'{') => {
                // Astro: class={`btn …`} or class={"btn"}; look for a quoted string inside.
                let inner = rest.trim_start_matches('{');
                if let Some(q) = ['"', '\'', '`'].into_iter().find(|q| inner.starts_with(*q)) {
                    Some(until_quote(&inner[1..], q))
                } else {
                    // Unquoted expression — treat as opaque; require an allowed token substring.
                    Some(inner.to_owned())
                }
            }
            _ => None,
        };
    }
    None
}

fn until_quote(s: &str, quote: char) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
            continue;
        }
        if c == quote {
            break;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
#[path = "site_buttons_tests.rs"]
mod tests;
