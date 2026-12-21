//! SQL DDL / name helpers for the team-scoped mutation gate.

/// Tables that declare a `team` or `team_id` column in CREATE TABLE / ADD COLUMN.
pub(super) fn tables_with_team_column(sql: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lower = sql.to_ascii_lowercase();
    let mut search = lower.as_str();
    while let Some(at) = search.find("create table") {
        let after = strip_create_opts(search[at + "create table".len()..].trim_start());
        let Some((name, rest)) = take_sql_name(after) else {
            search = &search[at + 1..];
            continue;
        };
        if let Some(body) = paren_body(rest.trim_start())
            && column_named_team(body)
        {
            found.push(name);
        }
        search = &search[at + 1..];
    }
    let mut search = lower.as_str();
    while let Some(at) = search.find("alter table") {
        let after = strip_alter_opts(search[at + "alter table".len()..].trim_start());
        let Some((name, rest)) = take_sql_name(after) else {
            search = &search[at + 1..];
            continue;
        };
        let stmt = rest.split("create table").next().unwrap_or(rest);
        let stmt = stmt.split("alter table").next().unwrap_or(stmt);
        if stmt.contains("add column team")
            || stmt.contains("add team")
            || stmt.contains("add column team_id")
            || stmt.contains("add team_id")
        {
            found.push(name);
        }
        search = &search[at + 1..];
    }
    found
}

fn strip_create_opts(s: &str) -> &str {
    strip_kw_seq(s, &["if", "not", "exists"]).unwrap_or(s)
}

fn strip_alter_opts(s: &str) -> &str {
    strip_kw_seq(s, &["if", "exists"]).unwrap_or(s)
}

fn strip_kw_seq<'a>(mut s: &'a str, words: &[&str]) -> Option<&'a str> {
    let start = s;
    for (i, word) in words.iter().enumerate() {
        s = s.trim_start();
        if !starts_kw(s, word) {
            return if i == 0 { None } else { Some(start) };
        }
        s = &s[word.len()..];
    }
    Some(s.trim_start())
}

fn starts_kw(s: &str, word: &str) -> bool {
    s.as_bytes().get(..word.len()).is_some_and(|head| head.eq_ignore_ascii_case(word.as_bytes()))
        && s.as_bytes()
            .get(word.len())
            .is_none_or(|c| c.is_ascii_whitespace() || *c == b'(' || *c == b'"' || *c == b'\'')
}

/// One SQL table name (last schema component), lowercased; strips `"quotes"` / `public.`.
pub(super) fn take_sql_name(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    let (mut last, mut rest) = take_one_ident(s)?;
    loop {
        let next = rest.trim_start();
        let Some(stripped) = next.strip_prefix('.') else {
            return Some((last, next));
        };
        let (part, after) = take_one_ident(stripped.trim_start())?;
        last = part;
        rest = after;
    }
}

fn take_one_ident(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some((rest[..end].to_ascii_lowercase(), &rest[end + 1..]));
    }
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    Some((s[..end].to_ascii_lowercase(), &s[end..]))
}

fn paren_body(rest: &str) -> Option<&str> {
    let start = rest.find('(')?;
    let mut depth = 0usize;
    for (i, c) in rest[start..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&rest[start + 1..start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn column_named_team(body: &str) -> bool {
    for part in body.split(',') {
        let col = part.split_whitespace().next().unwrap_or("");
        let col = col.trim_matches('"');
        if col == "team" || col == "team_id" {
            return true;
        }
    }
    false
}

pub(super) fn where_has_team(sql: &str) -> bool {
    let lower = sql.to_ascii_lowercase();
    let Some(where_at) = lower.find(" where ") else {
        return false;
    };
    let after = &lower[where_at + " where ".len()..];
    let end = where_clause_end(after);
    // Drop SQL comments / string literals so `-- team = $1` or `'team = 1'` cannot spoof a predicate.
    let clause = format!(" {} ", strip_sql_noise(&after[..end]));
    clause.contains(" team ")
        || clause.contains(" team=")
        || clause.contains(".team ")
        || clause.contains(".team=")
        || clause.contains(" team_id ")
        || clause.contains(" team_id=")
        || clause.contains(".team_id ")
        || clause.contains(".team_id=")
}

/// End of a WHERE clause: first unmatched `)`, top-level `;`, or a trailing clause keyword.
fn where_clause_end(after: &str) -> usize {
    let bytes = after.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < bytes.len() {
        if skip_sql_line_comment(bytes, &mut i) || skip_sql_block_comment(bytes, &mut i) {
            continue;
        }
        if skip_sql_string(bytes, &mut i) {
            continue;
        }
        let Some(&c) = bytes.get(i) else {
            break;
        };
        match c {
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
                i += 1;
            }
            b';' if depth == 0 => return i,
            _ if depth == 0 => {
                if let Some(at) = marker_at(after, i) {
                    return at;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    after.len()
}

fn marker_at(after: &str, i: usize) -> Option<usize> {
    let boundary = i == 0
        || after
            .as_bytes()
            .get(i.wrapping_sub(1))
            .is_some_and(|c| !(c.is_ascii_alphanumeric() || *c == b'_'));
    if !boundary {
        return None;
    }
    let rest = after.get(i..)?;
    for kw in ["returning", "order by", "group by", "limit", "union"] {
        if !rest.starts_with(kw) {
            continue;
        }
        let after_kw = rest.get(kw.len()..).unwrap_or("");
        if after_kw.is_empty()
            || after_kw.as_bytes().first().is_some_and(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
        {
            return Some(i);
        }
    }
    None
}

fn skip_sql_line_comment(bytes: &[u8], i: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'-') || bytes.get(*i + 1).copied() != Some(b'-') {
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

fn skip_sql_block_comment(bytes: &[u8], i: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'/') || bytes.get(*i + 1).copied() != Some(b'*') {
        return false;
    }
    *i += 2;
    while *i < bytes.len() {
        if bytes.get(*i).copied() == Some(b'*') && bytes.get(*i + 1).copied() == Some(b'/') {
            *i += 2;
            return true;
        }
        *i += 1;
    }
    true
}

fn skip_sql_string(bytes: &[u8], i: &mut usize) -> bool {
    if bytes.get(*i).copied() != Some(b'\'') {
        return false;
    }
    *i += 1;
    while let Some(&c) = bytes.get(*i) {
        *i += 1;
        if c == b'\'' {
            // SQL escape: ''
            if bytes.get(*i).copied() == Some(b'\'') {
                *i += 1;
                continue;
            }
            return true;
        }
    }
    true
}

/// Remove `-- …`, `/* … */`, and `'…'` so predicate scans see only real SQL tokens.
fn strip_sql_noise(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if skip_sql_line_comment(bytes, &mut i) || skip_sql_block_comment(bytes, &mut i) {
            out.push(' ');
            continue;
        }
        if bytes.get(i).copied() == Some(b'\'') {
            skip_sql_string(bytes, &mut i);
            out.push(' ');
            continue;
        }
        if let Some(&c) = bytes.get(i) {
            out.push(c as char);
            i += 1;
        }
    }
    out
}
