//! Static gate: a Postgres `UPDATE` that writes a `sealed*` column must not also write mutable metadata
//! columns (PR #83: webhook `update` raced `set_secret` / `reseal` by writing `sealed_secret` from a stale read).
//! Secret rotation may set sealed columns with `updated_at`, and a key swap may set `public_key` with `sealed_key`.
//! `INSERT … ON CONFLICT DO UPDATE` is left alone: connect/upsert paths replace the secret on purpose.

use std::path::{Path, PathBuf};

use crate::team_sql::{tokens, written};

const ADAPTER: &str = "crates/adapters/postgres/src";

/// Columns that may share a SET clause with a sealed column (secret rotation / key swap).
const WITH_SEALED: &[&str] = &["updated_at", "public_key"];

/// Finds `UPDATE … SET` statements that write sealed ciphertext beside unrelated metadata.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let files = match collect_rs(&root.join(ADAPTER)) {
        Ok(files) => files,
        Err(error) => return vec![format!("{ADAPTER} cannot be read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        if !production_source(&rel) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for literal in written(&text).literals {
            problems.extend(problems_in(&rel, &literal));
        }
    }
    problems
}

fn production_source(rel: &str) -> bool {
    rel.starts_with(ADAPTER) && rel.ends_with(".rs") && !rel.contains("/tests") && !rel.ends_with("_tests.rs")
}

fn collect_rs(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            out.extend(collect_rs(&path)?);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn is_sealed(column: &str) -> bool {
    column == "sealed" || column.starts_with("sealed_")
}

/// Problems in one SQL literal, or none.
fn problems_in(file: &str, sql: &str) -> Vec<String> {
    let tokens = tokens(sql);
    let mut problems = Vec::new();
    for set_at in update_set_positions(&tokens) {
        let columns = set_columns(&tokens, set_at);
        let sealed: Vec<&str> = columns.iter().copied().filter(|c| is_sealed(c)).collect();
        if sealed.is_empty() {
            continue;
        }
        let bad: Vec<&str> =
            columns.iter().copied().filter(|c| !is_sealed(c) && !WITH_SEALED.contains(c)).collect();
        if bad.is_empty() {
            continue;
        }
        problems.push(format!(
            "{file}: UPDATE writes sealed column(s) {} alongside metadata column(s) {}: a non-secret \
             metadata update must not write sealed ciphertext (PR #83); leave sealed to set_secret / reseal, \
             or only pair sealed with {}",
            sealed.join(", "),
            bad.join(", "),
            WITH_SEALED.join(", ")
        ));
    }
    problems
}

/// Indexes of `SET` that belong to a plain `UPDATE` (not `DO UPDATE` / `FOR UPDATE` / `ON UPDATE`).
fn update_set_positions(tokens: &[String]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        let before = i.checked_sub(1).and_then(|at| tokens.get(at)).map(String::as_str).unwrap_or("");
        let here = tokens.get(i).map(String::as_str).unwrap_or("");
        if here == "update"
            && !matches!(before, "for" | "do" | "on" | "key")
            && let Some(set_at) = next_word(tokens, i + 1, "set")
        {
            out.push(set_at);
            i = set_at + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn next_word(tokens: &[String], mut at: usize, word: &str) -> Option<usize> {
    let mut depth = 0usize;
    while let Some(token) = tokens.get(at).map(String::as_str) {
        match token {
            "(" => depth += 1,
            ")" | ";" if depth == 0 => break,
            ")" => depth -= 1,
            token if depth == 0 && token == word => return Some(at),
            _ => {}
        }
        at += 1;
    }
    None
}

/// Column names assigned in `SET` starting at `set_at` (`SET` itself).
/// Handles `col = expr` and parenthesized row assignment `(a, b) = ($1, $2)`.
fn set_columns(tokens: &[String], set_at: usize) -> Vec<&str> {
    let end = ["where", "returning", "from", ";", ")"];
    let mut columns = Vec::new();
    let mut at = set_at + 1;
    let mut depth = 0usize;
    while let Some(token) = tokens.get(at).map(String::as_str) {
        if depth == 0 && end.contains(&token) {
            break;
        }
        match token {
            "(" if depth == 0 && tokens.get(at + 1).is_some_and(|t| is_name(t)) => {
                // Parenthesized target list: SET (url, sealed_secret) = ($1, $2)
                at += 1;
                while let Some(here) = tokens.get(at).map(String::as_str) {
                    if here == ")" {
                        at += 1;
                        break;
                    }
                    if is_name(here) {
                        columns.push(here);
                    }
                    at += 1;
                }
                // Skip `=` and the RHS (usually another parenthesized row).
                if tokens.get(at).map(String::as_str) == Some("=") {
                    at += 1;
                }
                let mut rhs = 0usize;
                while let Some(here) = tokens.get(at).map(String::as_str) {
                    if rhs == 0 && (here == "," || end.contains(&here)) {
                        break;
                    }
                    match here {
                        "(" => rhs += 1,
                        ")" if rhs > 0 => rhs -= 1,
                        _ => {}
                    }
                    at += 1;
                }
                if tokens.get(at).map(String::as_str) == Some(",") {
                    at += 1;
                }
                continue;
            }
            "(" => depth += 1,
            ")" if depth > 0 => depth -= 1,
            _ if depth == 0 && is_name(token) && tokens.get(at + 1).map(String::as_str) == Some("=") => {
                columns.push(token);
                at += 2;
                // Skip the right-hand side until the next top-level comma or clause end.
                let mut rhs = 0usize;
                while let Some(here) = tokens.get(at).map(String::as_str) {
                    if rhs == 0 && (here == "," || end.contains(&here)) {
                        break;
                    }
                    match here {
                        "(" => rhs += 1,
                        ")" if rhs > 0 => rhs -= 1,
                        _ => {}
                    }
                    at += 1;
                }
                if tokens.get(at).map(String::as_str) == Some(",") {
                    at += 1;
                }
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    columns
}

fn is_name(token: &str) -> bool {
    let mut chars = token.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
#[path = "sealed_sql_tests.rs"]
mod tests;
