//! Rust string-literal scan for [`super::mutations`]: skips comments and char literals so an
//! unmatched `"` in a comment or a `'"'` / `b'"'` char cannot flip quote parity for the rest of the file.
//! Emits the inner text of every `"…"`, `b"…"`, `r"…"`, `r#"…"#"`, and `br#"…"#"` literal, those of one `concat!`
//! as the one text they make.

use super::parse::NOT_WRITTEN_HERE;

/// Ways to run a query this gate cannot read, as it is put together or read in when the program runs.
const BUILT: [&str; 4] = ["AssertSqlSafe", "QueryBuilder", "include_str", "raw_sql"];

/// What a file of Rust says in strings.
#[derive(Default)]
pub(crate) struct Written {
    pub literals: Vec<String>,
    /// Each of [`BUILT`] its code names.
    pub built: Vec<&'static str>,
}

/// Rust string / byte-string / raw-string literals, skipping comments and `'…'` / `b'…'` chars.
pub(crate) fn written(text: &str) -> Written {
    let bytes = text.as_bytes();
    let mut out = Written::default();
    // The text of the `concat!` being read, and how many brackets deep in it.
    let mut joined: Option<(String, usize)> = None;
    let mut i = 0usize;
    while let Some(&byte) = bytes.get(i) {
        if skip_line_comment(bytes, &mut i)
            || skip_block_comment(bytes, &mut i)
            || skip_char_lit(bytes, &mut i)
        {
            continue;
        }
        if let Some(lit) = take_raw_string(bytes, &mut i).or_else(|| take_normal_string(bytes, &mut i)) {
            let mut buf = lit;
            while let Some(more) = peek_adjacent_string(bytes, &mut i) {
                buf.push_str(&more);
            }
            match &mut joined {
                Some((whole, _)) => whole.push_str(&buf),
                None => out.literals.push(buf),
            }
            continue;
        }
        let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
        let end = i + bytes.get(i..).unwrap_or_default().iter().take_while(|c| word(c)).count();
        if let Some((whole, depth)) = &mut joined {
            match byte {
                b'(' | b'[' | b'{' => *depth += 1,
                b')' | b']' | b'}' => *depth -= 1,
                _ if *depth == 1 && end > i => whole.push_str(NOT_WRITTEN_HERE),
                _ => {}
            }
            if *depth == 0 {
                out.literals.extend(joined.take().map(|(whole, _)| whole));
            }
        } else if end > i {
            let name = bytes.get(i..end).unwrap_or_default();
            out.built.extend(BUILT.iter().filter(|built| built.as_bytes() == name));
            if name == b"concat" && matches!(bytes.get(end..end + 2), Some(b"!(" | b"![" | b"!{")) {
                joined = Some((String::new(), 1));
                i = end + 2;
                continue;
            }
        }
        i = end.max(i + 1);
    }
    out
}

/// `text` with its comments, strings and characters blanked, letter for letter, so that what is left is code, each
/// piece where it stood.
pub(crate) fn code_only(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut code = String::with_capacity(text.len());
    let mut i = 0usize;
    while let Some(&byte) = bytes.get(i) {
        let from = i;
        // Only these begin one: asked of every letter in the repository, the rest took a second of each check.
        let blank = matches!(byte, b'/' | b'\'' | b'"' | b'b' | b'r')
            && (skip_line_comment(bytes, &mut i)
                || skip_block_comment(bytes, &mut i)
                || skip_char_lit(bytes, &mut i)
                || take_raw_string(bytes, &mut i).is_some()
                || take_normal_string(bytes, &mut i).is_some());
        if !blank {
            // Outside a string, code is ASCII.
            code.push(if byte.is_ascii() { char::from(byte) } else { ' ' });
            i += 1;
            continue;
        }
        let blanked = bytes.get(from..i).unwrap_or_default();
        code.extend(blanked.iter().map(|byte| if *byte == b'\n' { '\n' } else { ' ' }));
    }
    code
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

/// Inner text of `r"…"`, `r#"…"#"`, `br"…"`, `br#"…"#"`. Returns `None` without advancing on mismatch.
fn take_raw_string(bytes: &[u8], i: &mut usize) -> Option<String> {
    let mut j = *i;
    if bytes.get(j).copied() == Some(b'b') {
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while bytes.get(j).copied() == Some(b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j).copied() != Some(b'"') {
        return None;
    }
    j += 1;
    let content_start = j;
    while j < bytes.len() {
        if bytes.get(j).copied() == Some(b'"') {
            let mut k = 0usize;
            while k < hashes && bytes.get(j + 1 + k).copied() == Some(b'#') {
                k += 1;
            }
            if k == hashes {
                let content =
                    String::from_utf8_lossy(bytes.get(content_start..j).unwrap_or(&[])).into_owned();
                *i = j + 1 + hashes;
                return Some(content);
            }
        }
        j += 1;
    }
    let content = String::from_utf8_lossy(bytes.get(content_start..).unwrap_or(&[])).into_owned();
    *i = bytes.len();
    Some(content)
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
            push_escape(&mut buf, bytes, &mut j);
            continue;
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

/// Decode one Rust string escape starting at `\` (`j` points at the backslash).
fn push_escape(buf: &mut String, bytes: &[u8], j: &mut usize) {
    *j += 1;
    let Some(&next) = bytes.get(*j) else {
        return;
    };
    match next {
        b'n' => {
            buf.push('\n');
            *j += 1;
        }
        b'r' => {
            buf.push('\r');
            *j += 1;
        }
        b't' => {
            buf.push('\t');
            *j += 1;
        }
        b'0' => {
            buf.push('\0');
            *j += 1;
        }
        b'\\' => {
            buf.push('\\');
            *j += 1;
        }
        b'"' => {
            buf.push('"');
            *j += 1;
        }
        b'\'' => {
            buf.push('\'');
            *j += 1;
        }
        b'\n' => {
            *j += 1;
            while bytes.get(*j).is_some_and(|c| matches!(*c, b' ' | b'\t')) {
                *j += 1;
            }
        }
        b'\r' => {
            *j += 1;
            if bytes.get(*j).copied() == Some(b'\n') {
                *j += 1;
            }
            while bytes.get(*j).is_some_and(|c| matches!(*c, b' ' | b'\t')) {
                *j += 1;
            }
        }
        b'x' => {
            *j += 1;
            for _ in 0..2 {
                if bytes.get(*j).is_some_and(|c| c.is_ascii_hexdigit()) {
                    *j += 1;
                }
            }
            // Keep SQL token boundaries intact without inventing an identifier char.
            buf.push(' ');
        }
        b'u' => {
            *j += 1;
            if bytes.get(*j).copied() == Some(b'{') {
                *j += 1;
                while bytes.get(*j).is_some_and(|c| *c != b'}') {
                    *j += 1;
                }
                if bytes.get(*j).copied() == Some(b'}') {
                    *j += 1;
                }
            }
            buf.push(' ');
        }
        other => {
            buf.push(other as char);
            *j += 1;
        }
    }
}

fn peek_adjacent_string(bytes: &[u8], i: &mut usize) -> Option<String> {
    let mut j = *i;
    while let Some(&c) = bytes.get(j) {
        match c {
            b' ' | b'\t' | b'\n' | b'\r' => j += 1,
            b'\\' if bytes.get(j + 1) == Some(&b'\n') => j += 2,
            b'\\' if bytes.get(j + 1) == Some(&b'\r') => {
                j += 2;
                if bytes.get(j) == Some(&b'\n') {
                    j += 1;
                }
            }
            _ => break,
        }
    }
    *i = j;
    take_raw_string(bytes, i).or_else(|| take_normal_string(bytes, i))
}
