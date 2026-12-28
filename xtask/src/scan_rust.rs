//! Quote-/comment-aware Rust source helpers for static gates.
//!
//! Operates on valid UTF-8 `&str` (never `b as char`), preserves `\n` for line numbers, and
//! distinguishes char literals from lifetimes so statement splitting stays correct.

/// Drop `//` and nested `/* … */` comments; keep string/char/raw-string contents and newlines.
pub(crate) fn strip_comments_preserving_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        let plain = plain(text, i);
        out.push_str(plain);
        i += plain.len();
        if take_char_or_lifetime(text, &mut i, &mut out) {
            continue;
        }
        if take_raw_string(text, &mut i, &mut out) {
            continue;
        }
        if take_normal_string(text, &mut i, &mut out) {
            continue;
        }
        if text.get(i..).is_some_and(|r| r.starts_with("//")) {
            i += 2;
            while i < text.len() && !text.get(i..).is_some_and(|r| r.starts_with('\n')) {
                i = next_boundary(text, i);
            }
            continue;
        }
        if text.get(i..).is_some_and(|r| r.starts_with("/*")) {
            i += 2;
            let mut depth = 1usize;
            while i < text.len() && depth > 0 {
                if text.get(i..).is_some_and(|r| r.starts_with("/*")) {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if text.get(i..).is_some_and(|r| r.starts_with("*/")) {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                if text.get(i..).is_some_and(|r| r.starts_with('\n')) {
                    out.push('\n');
                }
                i = next_boundary(text, i);
            }
            continue;
        }
        let Some(ch) = text.get(i..).and_then(|r| r.chars().next()) else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Split on `;` outside strings, raw strings, and real char literals (lifetimes are not quotes).
/// Each entry is `(1-based start line, statement text including the trailing ';')`.
pub(crate) fn split_rust_statements(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut start_line = 1usize;
    let mut line = 1usize;
    let mut i = 0usize;
    while i < text.len() {
        let before = i;
        if text.get(i..).is_some_and(|r| r.starts_with('\n')) {
            line += 1;
            i += 1;
            continue;
        }
        // Skip literals as whole units (copied into the statement via the start..end slice).
        if skip_char_or_lifetime(text, &mut i)
            || skip_raw_string(text, &mut i)
            || skip_normal_string(text, &mut i)
        {
            // Count newlines inside the skipped span.
            for ch in text.get(before..i).unwrap_or("").chars() {
                if ch == '\n' {
                    line += 1;
                }
            }
            continue;
        }
        if text.get(i..).is_some_and(|r| r.starts_with(';')) {
            let end = i + 1;
            let stmt = text.get(start..end).unwrap_or("").to_owned();
            if stmt.chars().any(|c| !c.is_whitespace()) {
                out.push((start_line, stmt));
            }
            i = end;
            start = i;
            start_line = if text.get(i..).is_some_and(|r| r.starts_with('\n')) { line + 1 } else { line };
            continue;
        }
        i = next_boundary(text, i);
    }
    if start < text.len() {
        let stmt = text.get(start..).unwrap_or("").to_owned();
        if stmt.chars().any(|c| !c.is_whitespace()) {
            out.push((start_line, stmt));
        }
    }
    out
}

/// `text` with nothing inside its strings and char literals but their newlines, so what is left is code alone.
/// Comments first: a quote in one is no string (`strip_comments_preserving_newlines`).
pub(crate) fn blank_literals(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, literal) in literals_of(text) {
        out.push_str(text.get(done..at).unwrap_or(""));
        out.extend(literal.chars().filter(|c| *c == '\n'));
        done = at + literal.len();
    }
    out.push_str(text.get(done..).unwrap_or(""));
    out
}

/// Each string, char literal and lifetime of `text` as it is written, its quotes too, and where it starts. Comments
/// first, as for `blank_literals`.
pub(crate) fn literals_of(text: &str) -> Vec<(usize, &str)> {
    let mut literals = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        i += plain(text, i).len();
        let before = i;
        if skip_char_or_lifetime(text, &mut i)
            || skip_raw_string(text, &mut i)
            || skip_normal_string(text, &mut i)
        {
            literals.push((before, text.get(before..i).unwrap_or("")));
            continue;
        }
        i = next_boundary(text, i);
    }
    literals
}

/// What of `text` from `i` on comes before the next character that may open a literal or a comment. Asking at each one
/// whether something opens there is most of what reading a file takes.
fn plain(text: &str, i: usize) -> &str {
    let rest = text.get(i..).unwrap_or_default();
    let bytes = rest.as_bytes();
    let opens = |at: usize| match bytes.get(at) {
        Some(b'"' | b'\'' | b'/') | None => true,
        Some(b'b' | b'r') => matches!(bytes.get(at + 1), Some(b'"' | b'\'' | b'#' | b'r')),
        Some(_) => false,
    };
    let mut end = 0;
    while !opens(end) {
        end += 1;
    }
    rest.get(..end).unwrap_or_default()
}

fn next_boundary(text: &str, i: usize) -> usize {
    text.get(i..).and_then(|r| r.chars().next()).map(|c| i + c.len_utf8()).unwrap_or(text.len())
}

/// `'x'`, `'\''`, `'\n'`, `'\x7f'`, `'\u{…}'`, `b'x'`, or a lifetime `'a` / `'static` / `'_`.
fn take_char_or_lifetime(text: &str, i: &mut usize, out: &mut String) -> bool {
    let start = *i;
    let Some(end) = char_or_lifetime_end(text, *i) else {
        return false;
    };
    out.push_str(text.get(start..end).unwrap_or(""));
    *i = end;
    true
}

fn skip_char_or_lifetime(text: &str, i: &mut usize) -> bool {
    match char_or_lifetime_end(text, *i) {
        Some(end) => {
            *i = end;
            true
        }
        None => false,
    }
}

/// End index (exclusive) of a char literal or lifetime starting at `i`, or `None`.
fn char_or_lifetime_end(text: &str, i: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut j = i;
    if bytes.get(j) == Some(&b'b') && bytes.get(j + 1) == Some(&b'\'') {
        j += 1;
    }
    if bytes.get(j) != Some(&b'\'') {
        return None;
    }
    let after = j + 1;
    let rest = text.get(after..)?;
    let mut chars = rest.chars();
    let n0 = chars.next()?;
    let after_n0 = after + n0.len_utf8();

    // Lifetime: `'ident` when not a one-char `'x'` literal.
    if (n0.is_alphabetic() || n0 == '_') && !text.get(after_n0..).is_some_and(|r| r.starts_with('\'')) {
        let mut end = after_n0;
        while let Some(c) = text.get(end..).and_then(|r| r.chars().next()) {
            if c.is_alphanumeric() || c == '_' {
                end += c.len_utf8();
            } else {
                break;
            }
        }
        return Some(end);
    }

    // Char / byte-char literal body.
    let mut k = after;
    if text.get(k..).is_some_and(|r| r.starts_with('\\')) {
        k += 1;
        if text.get(k..).is_some_and(|r| r.starts_with('x')) {
            // \xNN
            k += 1;
            for _ in 0..2 {
                if text.get(k..).is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_hexdigit())) {
                    k += 1;
                }
            }
        } else if text.get(k..).is_some_and(|r| r.starts_with('u')) {
            // \u{…}
            k += 1;
            if text.get(k..).is_some_and(|r| r.starts_with('{')) {
                k += 1;
                while k < text.len() && !text.get(k..).is_some_and(|r| r.starts_with('}')) {
                    k = next_boundary(text, k);
                }
                if text.get(k..).is_some_and(|r| r.starts_with('}')) {
                    k += 1;
                }
            }
        } else if let Some(c) = text.get(k..).and_then(|r| r.chars().next()) {
            k += c.len_utf8();
        }
    } else if let Some(c) = text.get(k..).and_then(|r| r.chars().next()) {
        k += c.len_utf8();
    }
    if text.get(k..).is_some_and(|r| r.starts_with('\'')) {
        k += 1;
    }
    Some(k)
}

fn take_raw_string(text: &str, i: &mut usize, out: &mut String) -> bool {
    match raw_string_end(text, *i) {
        Some(end) => {
            out.push_str(text.get(*i..end).unwrap_or(""));
            *i = end;
            true
        }
        None => false,
    }
}

fn skip_raw_string(text: &str, i: &mut usize) -> bool {
    match raw_string_end(text, *i) {
        Some(end) => {
            *i = end;
            true
        }
        None => false,
    }
}

fn raw_string_end(text: &str, i: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut j = i;
    if bytes.get(j) == Some(&b'b') {
        j += 1;
    }
    if bytes.get(j) != Some(&b'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while bytes.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    let close = format!("\"{}", "#".repeat(hashes));
    let closed = text.get(j..).and_then(|r| r.find(&close));
    Some(closed.map_or(text.len(), |at| j + at + close.len()))
}

fn take_normal_string(text: &str, i: &mut usize, out: &mut String) -> bool {
    match normal_string_end(text, *i) {
        Some(end) => {
            out.push_str(text.get(*i..end).unwrap_or(""));
            *i = end;
            true
        }
        None => false,
    }
}

fn skip_normal_string(text: &str, i: &mut usize) -> bool {
    match normal_string_end(text, *i) {
        Some(end) => {
            *i = end;
            true
        }
        None => false,
    }
}

fn normal_string_end(text: &str, i: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut j = i;
    if bytes.get(j) == Some(&b'b') && bytes.get(j + 1) == Some(&b'"') {
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    while j < text.len() {
        let Some(c) = text.get(j..).and_then(|r| r.chars().next()) else {
            break;
        };
        if c == '\\' {
            j += 1;
            if let Some(next) = text.get(j..).and_then(|r| r.chars().next()) {
                j += next.len_utf8();
            }
            continue;
        }
        if c == '"' {
            return Some(j + 1);
        }
        j += c.len_utf8();
    }
    Some(text.len())
}

#[cfg(test)]
#[path = "scan_rust_tests.rs"]
mod tests;
