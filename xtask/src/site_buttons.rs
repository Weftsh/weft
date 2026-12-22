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

/// Reads from the current `<` through the matching `>`, honouring quotes, backticks, and `{…}` depth.
fn read_open_tag(bytes: &[u8], i: &mut usize, line: &mut usize) -> String {
    let start = *i;
    *i += 1; // '<'
    let mut quote: Option<u8> = None;
    let mut brace_depth = 0usize;
    while *i < bytes.len() {
        let Some(c) = bytes.get(*i).copied() else {
            break;
        };
        if c == b'\n' {
            *line += 1;
        }
        match quote {
            Some(q) => {
                if c == b'\\' && matches!(q, b'"' | b'\'' | b'`') {
                    *i += 1;
                    if bytes.get(*i).copied() == Some(b'\n') {
                        *line += 1;
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' || c == b'`' {
                    quote = Some(c);
                } else if c == b'{' {
                    brace_depth = brace_depth.saturating_add(1);
                } else if c == b'}' {
                    brace_depth = brace_depth.saturating_sub(1);
                } else if c == b'>' && brace_depth == 0 {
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
    let Some(class) = class_attr(tag) else {
        return Some("missing class=");
    };
    let has_allowed = class_tokens(&class).any(|token| ALLOWED.contains(&token));
    if has_allowed { None } else { Some("class has no .btn / .cta / .button-quiet token") }
}

/// Tokens from a class value: whitespace/punctuation-split, quotes stripped.
fn class_tokens(class: &str) -> impl Iterator<Item = &str> {
    class
        .split(|c: char| {
            c.is_ascii_whitespace() || matches!(c, ',' | '[' | ']' | '{' | '}' | '(' | ')' | ':' | '?')
        })
        .filter_map(|tok| {
            let t = tok.trim_matches(|c| matches!(c, '"' | '\'' | '`' | '!' | '='));
            if t.is_empty() { None } else { Some(t) }
        })
}

/// Value of a standalone `class` / `class:list` attribute (not `data-class`, not text in quotes).
fn class_attr(tag: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut brace_depth = 0usize;
    while i < bytes.len() {
        let Some(c) = bytes.get(i).copied() else {
            break;
        };
        match quote {
            Some(q) => {
                if c == b'\\' && matches!(q, b'"' | b'\'' | b'`') {
                    i = i.saturating_add(2);
                    continue;
                }
                if c == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            None => {
                if c == b'"' || c == b'\'' || c == b'`' {
                    quote = Some(c);
                    i += 1;
                    continue;
                }
                if c == b'{' {
                    brace_depth = brace_depth.saturating_add(1);
                    i += 1;
                    continue;
                }
                if c == b'}' {
                    brace_depth = brace_depth.saturating_sub(1);
                    i += 1;
                    continue;
                }
                if brace_depth == 0 {
                    if let Some(value) = take_class_attr(bytes, i) {
                        return Some(value);
                    }
                    if is_attr_name_start(c) {
                        while bytes.get(i).is_some_and(|b| is_attr_name_byte(*b)) {
                            i += 1;
                        }
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn is_attr_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_attr_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b':'
}

/// At `i`, if a whitespace-bounded `class` / `class:list` attribute starts, return its value text.
fn take_class_attr(bytes: &[u8], i: usize) -> Option<String> {
    // Attribute names are only recognised after whitespace (so `data-class` never matches).
    if i == 0 || !bytes.get(i - 1).is_some_and(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let rest = bytes.get(i..)?;
    let name_len = if rest.get(..10).is_some_and(|w| w.eq_ignore_ascii_case(b"class:list")) {
        10usize
    } else if rest.get(..5).is_some_and(|w| w.eq_ignore_ascii_case(b"class")) {
        let next = rest.get(5).copied();
        // Reject `className` / `classic` / `class-foo` continuations; allow `=` / whitespace / end.
        if next.is_some_and(is_attr_name_byte) {
            return None;
        }
        5usize
    } else {
        return None;
    };
    let mut j = i + name_len;
    while bytes.get(j).is_some_and(|b| b.is_ascii_whitespace()) {
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'=') {
        return None;
    }
    j += 1;
    while bytes.get(j).is_some_and(|b| b.is_ascii_whitespace()) {
        j += 1;
    }
    match bytes.get(j).copied() {
        Some(b'"') => Some(until_delimiter(bytes, j + 1, b'"')),
        Some(b'\'') => Some(until_delimiter(bytes, j + 1, b'\'')),
        Some(b'`') => Some(until_delimiter(bytes, j + 1, b'`')),
        Some(b'{') => {
            let inner = braced_inner(bytes, j);
            // Prefer quoted string literals inside the expression (ternary / class:list array).
            Some(quoted_strings_in(&inner).unwrap_or(inner))
        }
        _ => None,
    }
}

fn until_delimiter(bytes: &[u8], mut i: usize, delim: u8) -> String {
    let mut out = String::new();
    while i < bytes.len() {
        let Some(c) = bytes.get(i).copied() else {
            break;
        };
        if c == b'\\' {
            i += 1;
            if let Some(next) = bytes.get(i).copied() {
                out.push(next as char);
                i += 1;
            }
            continue;
        }
        if c == delim {
            break;
        }
        out.push(c as char);
        i += 1;
    }
    out
}

fn braced_inner(bytes: &[u8], open: usize) -> String {
    let mut i = open + 1;
    let mut depth = 1usize;
    let start = i;
    while i < bytes.len() && depth > 0 {
        let Some(c) = bytes.get(i).copied() else {
            break;
        };
        if c == b'"' || c == b'\'' || c == b'`' {
            i += 1;
            while i < bytes.len() {
                let Some(q) = bytes.get(i).copied() else {
                    break;
                };
                if q == b'\\' {
                    i = i.saturating_add(2);
                    continue;
                }
                if q == c {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        i += 1;
    }
    String::from_utf8_lossy(bytes.get(start..i).unwrap_or_default()).into_owned()
}

/// Concatenate inner text of `"…"`, `'…'`, `` `…` `` literals in an expression, space-separated.
fn quoted_strings_in(expr: &str) -> Option<String> {
    let bytes = expr.as_bytes();
    let mut parts = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(c) = bytes.get(i).copied() else {
            break;
        };
        if c == b'"' || c == b'\'' || c == b'`' {
            parts.push(until_delimiter(bytes, i + 1, c));
            i += 1;
            while i < bytes.len() {
                let Some(q) = bytes.get(i).copied() else {
                    break;
                };
                if q == b'\\' {
                    i = i.saturating_add(2);
                    continue;
                }
                if q == c {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    let joined = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
    if joined.is_empty() { None } else { Some(joined) }
}

#[cfg(test)]
#[path = "site_buttons_tests.rs"]
mod tests;
