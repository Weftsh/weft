//! `MIGRATIONS` in `migrate.rs` must list every SQL file with a version that matches the file's
//! numeric prefix, in order `1..=N`. A renumbered file left at a stale version (PR #106) is applied
//! once `migrate()` filters `*v > COALESCE(MAX(version), 0)`, and every intermediate version is
//! then permanently skipped.

use std::collections::BTreeSet;
use std::path::Path;

use super::DIR;

/// Where `MIGRATIONS` is declared.
pub(crate) const MIGRATE_RS: &str = "crates/adapters/postgres/src/migrate.rs";

/// One live entry from `MIGRATIONS` (commented-out lines are not entries).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// 1-based line of the opening `(` of the tuple.
    pub line: usize,
    pub version: u32,
    /// Basename of the `include_str!` path, e.g. `0090_words.sql`.
    pub file: String,
}

/// Problems in `MIGRATE_RS` against the SQL files already found under [`DIR`].
pub(crate) fn registry(root: &Path, disk_files: &[String]) -> Vec<String> {
    let path = root.join(MIGRATE_RS);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => return vec![format!("{MIGRATE_RS} cannot be read: {error}")],
    };
    match parse_migrations(&text) {
        Ok(entries) => check_entries(&entries, disk_files),
        Err(error) => vec![error],
    }
}

/// Parses `const MIGRATIONS: … = &[ … ];`, skipping line and block comments.
pub(crate) fn parse_migrations(text: &str) -> Result<Vec<Entry>, String> {
    let bytes = text.as_bytes();
    let start = array_body_start(bytes)
        .ok_or_else(|| format!("{MIGRATE_RS}: could not find `const MIGRATIONS: … = &[`"))?;
    let mut i = start;
    let mut depth = 1usize;
    let mut entries = Vec::new();
    while i < bytes.len() && depth > 0 {
        if skip_line_comment(bytes, &mut i) || skip_block_comment(bytes, &mut i) {
            continue;
        }
        match bytes.get(i).copied() {
            Some(b'[') => {
                depth += 1;
                i += 1;
            }
            Some(b']') => {
                depth -= 1;
                i += 1;
            }
            Some(b'(') if depth == 1 => {
                let line = line_at(text, i);
                let entry = parse_entry(bytes, &mut i)
                    .map_err(|why| format!("{MIGRATE_RS}:{line}: migration entry {why}"))?;
                entries.push(Entry { line, ..entry });
            }
            Some(b'"' | b'b' | b'r') => {
                // Name / path strings belong inside a tuple; skip stray ones safely.
                if take_string(bytes, &mut i).is_none() {
                    i += 1;
                }
            }
            Some(_) => i += 1,
            None => break,
        }
    }
    if depth != 0 {
        return Err(format!("{MIGRATE_RS}: `MIGRATIONS` array is not closed"));
    }
    Ok(entries)
}

/// Version↔filename, `1..=N` order, and every disk file listed exactly once.
pub(crate) fn check_entries(entries: &[Entry], disk_files: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let mut listed = BTreeSet::new();
    for (at, entry) in entries.iter().enumerate() {
        let expected = u32::try_from(at).unwrap_or(u32::MAX).saturating_add(1);
        if entry.version != expected {
            found.push(format!(
                "{MIGRATE_RS}:{}: migration version is {}, expected {expected} (versions must be \
                 strictly sequential 1..=N with no gaps or duplicates; a jumped version permanently \
                 skips intermediates because migrate filters `*v > applied`)",
                entry.line, entry.version
            ));
        }
        match file_prefix(&entry.file) {
            Some(prefix) if prefix == entry.version => {}
            Some(prefix) => found.push(format!(
                "{MIGRATE_RS}:{}: version {} does not match include_str! filename `{}` (prefix {prefix}); \
                 a renumbered SQL file left at a stale version skips every migration between them",
                entry.line, entry.version, entry.file
            )),
            None => found.push(format!(
                "{MIGRATE_RS}:{}: include_str! path `{}` is not named `NNNN_words.sql`",
                entry.line, entry.file
            )),
        }
        if !listed.insert(entry.file.clone()) {
            found.push(format!(
                "{MIGRATE_RS}:{}: `{}` is listed in MIGRATIONS more than once",
                entry.line, entry.file
            ));
        }
    }
    let on_disk: BTreeSet<&str> = disk_files.iter().map(String::as_str).collect();
    for file in &listed {
        if !on_disk.contains(file.as_str()) {
            found.push(format!("{MIGRATE_RS}: MIGRATIONS lists `{file}`, but {DIR}/{file} is not on disk"));
        }
    }
    for file in disk_files {
        if !listed.contains(file) {
            found.push(format!(
                "{DIR}/{file} is not registered in {MIGRATE_RS} `MIGRATIONS`: a file that is not \
                 listed never runs"
            ));
        }
    }
    found
}

fn array_body_start(bytes: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i < bytes.len() {
        if skip_line_comment(bytes, &mut i) || skip_block_comment(bytes, &mut i) {
            continue;
        }
        // Anchor on `const MIGRATIONS` so later `MIGRATIONS.iter()` cannot steal the scan.
        if starts_with(bytes, i, b"const") && is_ident_boundary(bytes, i, b"const".len()) {
            i += b"const".len();
            skip_ws_comments(bytes, &mut i);
            if !starts_with(bytes, i, b"MIGRATIONS") || !is_ident_boundary(bytes, i, b"MIGRATIONS".len()) {
                continue;
            }
            i += b"MIGRATIONS".len();
            // Skip the type (`&[(i32, &str, &str)]`) until `=`, then take the value array's `[`.
            let mut saw_eq = false;
            while i < bytes.len() {
                if skip_line_comment(bytes, &mut i) || skip_block_comment(bytes, &mut i) {
                    continue;
                }
                match bytes.get(i).copied() {
                    Some(b'=') if !saw_eq => {
                        saw_eq = true;
                        i += 1;
                    }
                    Some(b'[') if saw_eq => return Some(i + 1),
                    Some(b';') | None => break,
                    Some(_) => i += 1,
                }
            }
            return None;
        }
        i += 1;
    }
    None
}

fn is_ident_boundary(bytes: &[u8], start: usize, len: usize) -> bool {
    let before_ok =
        start == 0 || bytes.get(start - 1).is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'));
    let after_ok = bytes.get(start + len).is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'));
    before_ok && after_ok
}

fn parse_entry(bytes: &[u8], i: &mut usize) -> Result<Entry, String> {
    expect(bytes, i, b'(')?;
    skip_ws_comments(bytes, i);
    let version = take_u32(bytes, i).ok_or_else(|| "needs an integer version".to_owned())?;
    skip_ws_comments(bytes, i);
    expect(bytes, i, b',')?;
    skip_ws_comments(bytes, i);
    take_string(bytes, i).ok_or_else(|| "needs a name string".to_owned())?;
    skip_ws_comments(bytes, i);
    expect(bytes, i, b',')?;
    skip_ws_comments(bytes, i);
    if !starts_with(bytes, *i, b"include_str!") {
        return Err("needs include_str!(…)".to_owned());
    }
    *i += b"include_str!".len();
    skip_ws_comments(bytes, i);
    expect(bytes, i, b'(')?;
    skip_ws_comments(bytes, i);
    let path = take_string(bytes, i).ok_or_else(|| "needs an include_str! path".to_owned())?;
    // rustfmt (max_width = 110) wraps long tuples and leaves a trailing comma after
    // include_str!(…) and after the last tuple field.
    expect_close(bytes, i)?;
    expect_close(bytes, i)?;
    let file = path.rsplit('/').next().unwrap_or(&path).to_owned();
    Ok(Entry { line: 0, version, file })
}

/// Optional trailing `,` (and whitespace/comments) before a closing `)`.
fn expect_close(bytes: &[u8], i: &mut usize) -> Result<(), String> {
    skip_ws_comments(bytes, i);
    if bytes.get(*i).copied() == Some(b',') {
        *i += 1;
        skip_ws_comments(bytes, i);
    }
    expect(bytes, i, b')')
}

fn file_prefix(name: &str) -> Option<u32> {
    let stem = name.strip_suffix(".sql")?;
    let (digits, _) = stem.split_once('_')?;
    (digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit())).then(|| digits.parse().ok())?
}

fn take_u32(bytes: &[u8], i: &mut usize) -> Option<u32> {
    let start = *i;
    while bytes.get(*i).is_some_and(u8::is_ascii_digit) {
        *i += 1;
    }
    if *i == start {
        return None;
    }
    std::str::from_utf8(bytes.get(start..*i)?).ok()?.parse().ok()
}

fn take_string(bytes: &[u8], i: &mut usize) -> Option<String> {
    if bytes.get(*i).copied() != Some(b'"') {
        return None;
    }
    *i += 1;
    let mut out = String::new();
    while let Some(&c) = bytes.get(*i) {
        *i += 1;
        match c {
            b'"' => return Some(out),
            b'\\' => {
                let &n = bytes.get(*i)?;
                *i += 1;
                out.push(n as char);
            }
            _ => out.push(c as char),
        }
    }
    None
}

fn expect(bytes: &[u8], i: &mut usize, want: u8) -> Result<(), String> {
    if bytes.get(*i).copied() != Some(want) {
        return Err(format!("expected `{}`", want as char));
    }
    *i += 1;
    Ok(())
}

fn skip_ws_comments(bytes: &[u8], i: &mut usize) {
    loop {
        while bytes.get(*i).is_some_and(u8::is_ascii_whitespace) {
            *i += 1;
        }
        if skip_line_comment(bytes, i) || skip_block_comment(bytes, i) {
            continue;
        }
        break;
    }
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

fn starts_with(bytes: &[u8], i: usize, needle: &[u8]) -> bool {
    bytes.get(i..).is_some_and(|rest| rest.starts_with(needle))
}

fn line_at(text: &str, byte: usize) -> usize {
    text.get(..byte).map(|before| before.bytes().filter(|&b| b == b'\n').count() + 1).unwrap_or(1)
}
