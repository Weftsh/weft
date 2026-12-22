//! An `UPDATE` in the Postgres adapter that writes a sealed column writes nothing else of the row. A webhook's new URL
//! was once saved together with its secret, as the row had been read a moment before: a secret replaced in between, or
//! sealed again under a new `WEFT_SECRET_KEY` (decision 0176), was put back as it was, and no later delivery was signed
//! with the secret the receiver holds.

use super::Code;
use crate::team_sql::parse::tokens;
use crate::team_sql::rust::written;

const ADAPTER: &str = "crates/adapters/postgres/src/";

/// What may be written with a sealed column, as it says something of the secret itself: when it was replaced, and the
/// public half of a key.
const OF_THE_SECRET: [&str; 2] = ["updated_at", "public_key"];

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    let adapter = code.iter().filter(|(file, text)| file.starts_with(ADAPTER) && text.contains("sealed"));
    adapter
        .flat_map(|(file, text)| {
            let literals = written(text).literals;
            literals.iter().flat_map(|sql| together(sql)).map(|both| told(file, &both)).collect::<Vec<_>>()
        })
        .collect()
}

/// A sealed column, and what an `UPDATE` writes beside it.
type Both = (String, Vec<String>);

fn told(file: &str, (sealed, others): &Both) -> String {
    format!(
        "{file}: an UPDATE writes {sealed} together with {}: if the secret was replaced or sealed again since the row \
         was read, this puts the old one back. Leave {sealed} out of it, and replace a secret in an UPDATE of its own \
         (as `set_secret` and `reseal` do), or have its WHERE say `{sealed} = ` the bytes that were read",
        others.join(", ")
    )
}

/// Each sealed column of `sql` that an `UPDATE` writes, whatever its row holds by then, with something else of the row.
fn together(sql: &str) -> Vec<Both> {
    if !sql.contains("sealed") {
        return Vec::new();
    }
    let query = tokens(sql);
    let mut found = Vec::new();
    for (sets, held) in updates(&query) {
        let columns = sets.iter().flat_map(|set| columns(set));
        let (sealed, others): (Vec<&str>, Vec<&str>) =
            columns.partition(|column| *column == "sealed" || column.starts_with("sealed_"));
        let others: Vec<String> =
            others.into_iter().filter(|column| !OF_THE_SECRET.contains(column)).map(str::to_owned).collect();
        // Taken away, or put only where the bytes read still are, it can undo no one's change.
        let safe = |column: &str| {
            let is = |words: &[String], said: [&str; 3]| words.iter().map(String::as_str).eq(said);
            sets.iter().any(|set| is(set, [column, "=", "null"]))
                || held.windows(2).any(|pair| pair.iter().map(String::as_str).eq([column, "="]))
                    && !held.iter().any(|word| word == "or")
        };
        let stale = sealed.into_iter().filter(|column| !others.is_empty() && !safe(column));
        found.extend(stale.map(|column| (column.to_owned(), others.clone())));
    }
    found
}

/// What each `UPDATE` in `query` sets, one assignment each, and its `WHERE`, if it has one. An upsert's `DO UPDATE` is
/// none: connecting something again replaces its secret on purpose.
fn updates(query: &[String]) -> Vec<(Vec<&[String]>, &[String])> {
    let at = |at: usize| query.get(at).map_or("", String::as_str);
    let mut found = Vec::new();
    for update in (0..query.len()).filter(|here| at(*here) == "update") {
        let part_of_another = update > 0 && matches!(at(update - 1), "do" | "for" | "key" | "on");
        // `ONLY`, a schema and another name may stand between: `UPDATE ONLY weft.projects AS p SET`.
        let set = (update + 1..update + 9).find(|here| at(*here) == "set");
        let Some(set) = set.filter(|_| !part_of_another) else { continue };
        let (mut sets, mut from) = (Vec::new(), set);
        while at(from) == "set" || at(from) == "," {
            let to = ends(query, from + 1, &[",", "from", "where", "returning"]);
            sets.push(query.get(from + 1..to).unwrap_or_default());
            from = to;
        }
        let held = ends(query, from, &["where"]);
        let held = query.get(held..ends(query, held, &["returning"])).unwrap_or_default();
        found.push((sets, held));
    }
    found
}

/// Where the clause `from` is in ends: at one of `words` in none of its parentheses, or with its statement.
fn ends(query: &[String], from: usize, words: &[&str]) -> usize {
    let mut depth = 0usize;
    for (at, word) in query.iter().enumerate().skip(from) {
        match word.as_str() {
            "(" => depth += 1,
            ")" | ";" if depth == 0 => return at,
            ")" => depth -= 1,
            word if depth == 0 && words.contains(&word) => return at,
            _ => {}
        }
    }
    query.len()
}

/// The columns an assignment writes: `url` of `url = $1`, both of `(url, enabled) = ($1, $2)`.
fn columns(set: &[String]) -> impl Iterator<Item = &str> {
    let written = set.iter().map(String::as_str).take_while(|word| *word != "=");
    written.filter(|word| word.starts_with(|c: char| c.is_alphabetic() || c == '_'))
}

#[cfg(test)]
#[path = "sealed_sql_tests.rs"]
mod tests;
