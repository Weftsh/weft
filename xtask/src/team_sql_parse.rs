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
    s.as_bytes()
        .get(..word.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(word.as_bytes()))
        && s.as_bytes().get(word.len()).is_none_or(|c| {
            c.is_ascii_whitespace() || *c == b'(' || *c == b'"' || *c == b'\''
        })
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
    let clause = format!(" {} ", &after[..end]);
    clause.contains(" team ")
        || clause.contains(" team=")
        || clause.contains(".team ")
        || clause.contains(".team=")
        || clause.contains(" team_id ")
        || clause.contains(" team_id=")
        || clause.contains(".team_id ")
        || clause.contains(".team_id=")
}

fn where_clause_end(after: &str) -> usize {
    let mut end = after.len();
    for marker in [" returning ", " order by ", " group by ", " limit ", " union "] {
        if let Some(at) = after.find(marker) {
            end = end.min(at);
        }
    }
    if let Some(at) = after.find(';') {
        end = end.min(at);
    }
    end
}
