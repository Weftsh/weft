//! Rust string-literal scan for [`super::mutations`]: skips comments and char literals so an
//! unmatched `"` in a comment or a `'"'` / `b'"'` char cannot flip quote parity for the rest of the file.

/// Rust `"…"` / `b"…"` / raw `r#"…"#" ` literals, skipping comments and `'…'` / `b'…'` chars.
pub(super) fn rust_string_literals(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if skip_line_comment(bytes, &mut i)
            || skip_block_comment(bytes, &mut i)
            || skip_char_lit(bytes, &mut i)
            || skip_raw_string(bytes, &mut i)
        {
            continue;
        }
        if let Some(lit) = take_normal_string(bytes, &mut i) {
            let mut buf = lit;
            while let Some(more) = peek_adjacent_string(bytes, &mut i) {
                buf.push_str(&more);
            }
            out.push(buf);
            continue;
        }
        i += 1;
    }
    out
}

fn skip_line_comment(bytes: &[u8], i: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'/') || bytes.get(*i + 1).copied() != Some(b'/') {
        return false;
    }
    *i += 2;
    while let Some(&c) = bytes.get(*i) {
        *i += 1;
        if c == b'\n' {
            break;
        }
    }
    true
}

fn skip_block_comment(bytes: &[u8], i: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'/') || bytes.get(*i + 1).copied() != Some(b'*') {
        return false;
    }
    *i += 2;
    let mut depth = 1usize;
    while *i < bytes.len() && depth > 0 {
        if bytes.get(*i).copied() == Some(b'/') && bytes.get(*i + 1).copied() == Some(b'*') {
            depth += 1;
            *i += 2;
            continue;
        }
        if bytes.get(*i).copied() == Some(b'*') && bytes.get(*i + 1).copied() == Some(b'/') {
            depth -= 1;
            *i += 2;
            continue;
        }
        *i += 1;
    }
    true
}

fn skip_char_lit(bytes: &[u8], i: &mut usize) -> bool {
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
    // Lifetime `'foo` / `'a` when not a single-char `'x'`.
    if (n0.is_ascii_alphabetic() || n0 == b'_') && bytes.get(after + 1).copied() != Some(b'\'') {
        *i = after + 1;
        while bytes.get(*i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            *i += 1;
        }
        return true;
    }
    *i = after;
    if bytes.get(*i).copied() == Some(b'\\') {
        *i += 1;
        if *i < bytes.len() {
            *i += 1;
        }
    } else if *i < bytes.len() {
        *i += 1;
    }
    if bytes.get(*i).copied() == Some(b'\'') {
        *i += 1;
    }
    true
}

fn skip_raw_string(bytes: &[u8], i: &mut usize) -> bool {
    let mut j = *i;
    if bytes.get(j).copied() == Some(b'b') {
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'r') {
        return false;
    }
    j += 1;
    let mut hashes = 0usize;
    while bytes.get(j).copied() == Some(b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'"') {
        return false;
    }
    j += 1;
    while j < bytes.len() {
        if bytes.get(j).copied() == Some(b'"') {
            let mut k = 0usize;
            while k < hashes && bytes.get(j + 1 + k).copied() == Some(b'#') {
                k += 1;
            }
            if k == hashes {
                *i = j + 1 + hashes;
                return true;
            }
        }
        j += 1;
    }
    *i = bytes.len();
    true
}

fn take_normal_string(bytes: &[u8], i: &mut usize) -> Option<String> {
    let mut j = *i;
    if bytes.get(j).copied() == Some(b'b') {
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'"') {
        return None;
    }
    j += 1;
    let mut buf = String::new();
    while let Some(&c) = bytes.get(j) {
        if c == b'\\' {
            if let Some(&next) = bytes.get(j + 1) {
                buf.push(next as char);
                j += 2;
                continue;
            }
            break;
        }
        if c == b'"' {
            *i = j + 1;
            return Some(buf);
        }
        buf.push(c as char);
        j += 1;
    }
    *i = j;
    Some(buf)
}

fn peek_adjacent_string(bytes: &[u8], i: &mut usize) -> Option<String> {
    let mut j = *i;
    while let Some(&c) = bytes.get(j) {
        match c {
            b' ' | b'\t' | b'\n' | b'\r' => j += 1,
            b'\\' if bytes.get(j + 1) == Some(&b'\n') => j += 2,
            _ => break,
        }
    }
    *i = j;
    take_normal_string(bytes, i)
}
