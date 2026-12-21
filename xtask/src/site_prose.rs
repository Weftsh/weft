//! Marketing `content*.ts` strings must not hold Markdown backticks. PR #88 rendered
//! `` `.github/workflows/…` `` from a quoted prose string into public HTML; identifiers belong in
//! semantic `<code>` in the `.astro` template. Comments and template-literal delimiters are fine;
//! a backtick inside `'…'` / `"…"` or an escaped `` \` `` inside a template is not.

use std::path::{Path, PathBuf};

const CONTENT_DIR: &str = "web/site/src";

/// Problems for one file's text (used by the gate and unit tests).
pub(crate) fn problems_in(path: &str, text: &str) -> Vec<String> {
    scan(text)
        .into_iter()
        .map(|(line, kind)| {
            format!(
                "{path}:{line}: Markdown backtick in a {kind} content string; render semantic \
                 <code> tags in the .astro template instead of raw `…` in content*.ts strings (PR #88)"
            )
        })
        .collect()
}

/// Every `web/site/src/content.ts` and `content-*.ts` must keep Markdown backticks out of quoted prose.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let files = match content_files(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("{CONTENT_DIR}: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("{}: {error}", rel.display()));
                continue;
            }
        };
        problems.extend(problems_in(&rel.display().to_string(), &text));
    }
    problems
}

fn content_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let dir = root.join(CONTENT_DIR);
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "content.ts" || (name.starts_with("content-") && name.ends_with(".ts")) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// Line numbers (1-based) and string kind (`"…"`, `'…'`, or template) of each forbidden backtick.
fn scan(text: &str) -> Vec<(usize, &'static str)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    while i < bytes.len() {
        if bytes.get(i).copied() == Some(b'\n') {
            line += 1;
            i += 1;
            continue;
        }
        if skip_line_comment(bytes, &mut i, &mut line) || skip_block_comment(bytes, &mut i, &mut line) {
            continue;
        }
        match bytes.get(i).copied() {
            Some(b'\'') => out.extend(scan_quoted(bytes, &mut i, &mut line, b'\'', "'…'")),
            Some(b'"') => out.extend(scan_quoted(bytes, &mut i, &mut line, b'"', "\"…\"")),
            Some(b'`') => out.extend(scan_template(bytes, &mut i, &mut line)),
            Some(_) => i += 1,
            None => break,
        }
    }
    out
}

fn skip_line_comment(bytes: &[u8], i: &mut usize, line: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'/') || bytes.get(*i + 1).copied() != Some(b'/') {
        return false;
    }
    *i += 2;
    while let Some(&c) = bytes.get(*i) {
        *i += 1;
        if c == b'\n' {
            *line += 1;
            break;
        }
    }
    true
}

fn skip_block_comment(bytes: &[u8], i: &mut usize, line: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'/') || bytes.get(*i + 1).copied() != Some(b'*') {
        return false;
    }
    *i += 2;
    while *i < bytes.len() {
        let c = bytes.get(*i).copied();
        if c == Some(b'*') && bytes.get(*i + 1).copied() == Some(b'/') {
            *i += 2;
            break;
        }
        if c == Some(b'\n') {
            *line += 1;
        }
        *i += 1;
    }
    true
}

fn scan_quoted(
    bytes: &[u8],
    i: &mut usize,
    line: &mut usize,
    quote: u8,
    kind: &'static str,
) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    *i += 1; // opening quote
    while *i < bytes.len() {
        let c = bytes.get(*i).copied();
        if c == Some(b'\\') {
            // Skip the escape; a `\`` still plants a literal backtick in the string value.
            *i += 1;
            if let Some(&next) = bytes.get(*i) {
                if next == b'`' {
                    found.push((*line, kind));
                }
                if next == b'\n' {
                    *line += 1;
                }
                *i += 1;
            }
            continue;
        }
        if c == Some(quote) {
            *i += 1;
            break;
        }
        if c == Some(b'`') {
            found.push((*line, kind));
        }
        if c == Some(b'\n') {
            *line += 1;
        }
        *i += 1;
    }
    found
}

/// Template literal: delimiters are fine; `` \` `` inside is Markdown smuggled into a template.
/// `${…}` expressions are scanned with the same string rules.
fn scan_template(bytes: &[u8], i: &mut usize, line: &mut usize) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    *i += 1; // opening `
    while *i < bytes.len() {
        let c = bytes.get(*i).copied();
        if c == Some(b'\\') {
            *i += 1;
            if let Some(&next) = bytes.get(*i) {
                if next == b'`' {
                    found.push((*line, "template"));
                }
                if next == b'\n' {
                    *line += 1;
                }
                *i += 1;
            }
            continue;
        }
        if c == Some(b'`') {
            *i += 1;
            break;
        }
        if c == Some(b'$') && bytes.get(*i + 1).copied() == Some(b'{') {
            *i += 2;
            found.extend(scan_expression(bytes, i, line));
            continue;
        }
        if c == Some(b'\n') {
            *line += 1;
        }
        *i += 1;
    }
    found
}

/// Scan until the matching `}` of a `${…}`, counting nested braces; apply string/comment rules inside.
fn scan_expression(bytes: &[u8], i: &mut usize, line: &mut usize) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    let mut depth = 1usize;
    while *i < bytes.len() && depth > 0 {
        if bytes.get(*i).copied() == Some(b'\n') {
            *line += 1;
            *i += 1;
            continue;
        }
        if skip_line_comment(bytes, i, line) || skip_block_comment(bytes, i, line) {
            continue;
        }
        match bytes.get(*i).copied() {
            Some(b'\'') => found.extend(scan_quoted(bytes, i, line, b'\'', "'…'")),
            Some(b'"') => found.extend(scan_quoted(bytes, i, line, b'"', "\"…\"")),
            Some(b'`') => found.extend(scan_template(bytes, i, line)),
            Some(b'{') => {
                depth += 1;
                *i += 1;
            }
            Some(b'}') => {
                depth -= 1;
                *i += 1;
            }
            Some(_) => *i += 1,
            None => break,
        }
    }
    found
}

#[cfg(test)]
#[path = "site_prose_tests.rs"]
mod tests;
