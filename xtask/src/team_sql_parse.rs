//! A small reader of the SQL the team gate judges: its tokens, the statements that change rows, what their own `WHERE`
//! holds, and the tables migrations give a `team` column. It reads what this repo writes and no more; where it cannot
//! tell, a statement counts as holding nothing.

use std::collections::BTreeSet;

/// Where a query was put together with something that is not a literal: `concat!`'s macros.
pub(super) const NOT_WRITTEN_HERE: &str = "\u{1}";

/// A name or keyword in lower case, a `$1`, an operator or a mark. A string is `'` alone, and a comment nothing, so what
/// either says is never read as SQL.
pub(super) fn tokens(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = sql;
    while let Some(first) = rest.chars().next() {
        let until = |end: &str, from: usize| {
            rest.get(from..).and_then(|after| after.find(end)).map_or(rest.len(), |at| from + at + end.len())
        };
        let run = |part: fn(char) -> bool| rest.find(|c| !part(c)).unwrap_or(rest.len());
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let (taken, token) = match first {
            _ if first.is_whitespace() => (first.len_utf8(), None),
            '-' if rest.starts_with("--") => (until("\n", 2), None),
            '/' if rest.starts_with("/*") => (comment_end(rest), None),
            '\'' => (string_end(rest), Some("'".to_owned())),
            '"' => {
                let end = until("\"", 1);
                (end, rest.get(1..end.saturating_sub(1)).map(str::to_lowercase))
            }
            '$' => {
                let tag =
                    1 + rest.get(1..).map_or(0, |after| after.find(|c| !word(c)).unwrap_or(after.len()));
                match rest.get(..=tag) {
                    Some(quote) if quote.ends_with('$') => (until(quote, tag + 1), Some("'".to_owned())),
                    _ => (tag, rest.get(..tag).map(str::to_owned)),
                }
            }
            _ if word(first) => {
                let end = run(|c| c.is_alphanumeric() || c == '_');
                (end, rest.get(..end).map(str::to_lowercase))
            }
            '<' | '>' | '=' | '!' | '|' | ':' => {
                let end = run(|c| matches!(c, '<' | '>' | '=' | '!' | '|' | ':'));
                (end, rest.get(..end).map(str::to_owned))
            }
            _ => (first.len_utf8(), Some(first.to_string())),
        };
        out.extend(token);
        rest = rest.get(taken..).unwrap_or_default();
    }
    out
}

/// Where the block comment `text` starts with ends: Postgres nests them.
fn comment_end(text: &str) -> usize {
    let (mut depth, mut at) = (0usize, 0usize);
    while let Some(here) = text.get(at..).filter(|here| !here.is_empty()) {
        match here {
            _ if here.starts_with("/*") => (depth, at) = (depth + 1, at + 2),
            _ if here.starts_with("*/") => (depth, at) = (depth - 1, at + 2),
            _ => at += here.chars().next().map_or(1, char::len_utf8),
        }
        if depth == 0 {
            break;
        }
    }
    at
}

/// Where the string `text` starts with ends, a doubled quote in it being one of its own.
fn string_end(text: &str) -> usize {
    let mut at = 1;
    while let Some(quote) = text.get(at..).and_then(|after| after.find('\'')) {
        at += quote + 1;
        if !text.get(at..).is_some_and(|after| after.starts_with('\'')) {
            return at;
        }
        at += 1;
    }
    text.len()
}

/// A statement that changes rows, wherever in the query it stands (a `WITH`, the second of two).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Mutation {
    pub kind: &'static str,
    /// Its table; [`NOT_WRITTEN_HERE`] when the query names it at run time.
    pub table: String,
    /// The columns of the row changed that its own `WHERE` holds to something the caller gave, or an upsert's conflict
    /// is on: every one of them must match for a row to change.
    pub held: Vec<String>,
}

pub(super) fn mutations(query: &[String]) -> Vec<Mutation> {
    let sql = Sql(query);
    let mut out = Vec::new();
    for at in 0..query.len() {
        let before = at.checked_sub(1).map_or("", |at| sql.at(at));
        let found = match (sql.at(at), sql.at(at + 1)) {
            // `FOR UPDATE`, `DO UPDATE` and `ON UPDATE` are parts of other statements.
            ("update", _) if !matches!(before, "for" | "do" | "on" | "key") => sql.update(at + 1),
            ("delete", "from") if before != "on" => Some(sql.delete(at + 2)),
            ("insert", "into") => sql.upsert(at + 2),
            ("merge", "into") => {
                Some(Mutation { kind: "MERGE", table: sql.table(at + 2).0, held: Vec::new() })
            }
            ("truncate", _) => {
                let end = sql.next("", at).unwrap_or(at);
                let names = query.get(at + 1..end).unwrap_or_default();
                out.extend(names.iter().map(|table| Mutation {
                    kind: "TRUNCATE",
                    table: table.clone(),
                    held: Vec::new(),
                }));
                None
            }
            _ => None,
        };
        out.extend(found);
    }
    out
}

struct Sql<'a>(&'a [String]);

impl<'a> Sql<'a> {
    fn at(&self, at: usize) -> &'a str {
        self.0.get(at).map_or("", String::as_str)
    }

    /// The table named at `at` (its schema left out), what else it is called there, and where that ends.
    fn table(&self, mut at: usize) -> (String, Vec<&'a str>, usize) {
        if self.at(at) == "only" {
            at += 1;
        }
        let mut table = self.at(at);
        if table == "{" {
            // `format!`'s `{name}`.
            let end = (at..self.0.len()).find(|at| self.at(*at) == "}").unwrap_or(at);
            return (NOT_WRITTEN_HERE.to_owned(), Vec::new(), end + 1);
        }
        while self.at(at + 1) == "." {
            at += 2;
            table = self.at(at);
        }
        at += 1;
        if self.at(at) == "*" {
            at += 1;
        }
        let next = self.at(at);
        if next == "as" {
            return (table.to_owned(), vec![self.at(at + 1)], at + 2);
        }
        let clause = ["set", "using", "where", "returning", "select", "values", "default", "on", "with"];
        if is_name(next) && !clause.contains(&next) {
            return (table.to_owned(), vec![next], at + 1);
        }
        (table.to_owned(), vec![table], at)
    }

    /// The first `word` from `at` on that stands in this statement itself, in none of its parentheses; or its end.
    fn next(&self, word: &str, mut at: usize) -> Option<usize> {
        let mut depth = 0usize;
        while at < self.0.len() {
            match self.at(at) {
                "(" => depth += 1,
                ")" | ";" if depth == 0 => break,
                ")" => depth -= 1,
                token if depth == 0 && token == word => return Some(at),
                _ => {}
            }
            at += 1;
        }
        (word.is_empty()).then_some(at)
    }

    /// What its `WHERE`, from `at` on, holds columns of the row called `names` to.
    fn held(&self, at: usize, names: &[&str]) -> Vec<String> {
        let Some(from) = self.next("where", at) else { return Vec::new() };
        let to = self.next("returning", from).or_else(|| self.next("", from)).unwrap_or(from);
        let clause = self.0.get(from + 1..to).unwrap_or_default();
        conditions(clause).into_iter().filter_map(|condition| held_column(condition, names)).collect()
    }

    fn update(&self, at: usize) -> Option<Mutation> {
        let (table, names, at) = self.table(at);
        // Prose, unless it goes on to set something.
        (self.at(at) == "set").then(|| Mutation { kind: "UPDATE", table, held: self.held(at, &names) })
    }

    fn delete(&self, at: usize) -> Mutation {
        let (table, names, at) = self.table(at);
        Mutation { kind: "DELETE", table, held: self.held(at, &names) }
    }

    /// `ON CONFLICT … DO UPDATE`: the row in the way, whoever's it is, is changed.
    fn upsert(&self, at: usize) -> Option<Mutation> {
        let (table, names, at) = self.table(at);
        let conflict = self.next("conflict", at)?;
        let update = self.next("do", conflict).filter(|at| self.at(at + 1) == "update")?;
        let on = self.0.get(conflict + 1..update).unwrap_or_default();
        let columns = match on {
            [open, columns @ ..] if open == "(" => columns.split(|token| token == ")").next(),
            _ => None,
        };
        let mut held = self.held(update, &names);
        // Each alone between commas, and not in an expression.
        held.extend(columns.unwrap_or_default().split(|token| token == ",").filter_map(
            |column| match column {
                [column] if is_name(column) => Some(column.clone()),
                _ => None,
            },
        ));
        Some(Mutation { kind: "INSERT … ON CONFLICT DO UPDATE", table, held })
    }
}

fn is_name(token: &str) -> bool {
    token.starts_with(|c: char| c.is_alphabetic() || c == '_')
}

/// Where each token stands: how many parentheses it is in.
fn top(clause: &[String]) -> impl Iterator<Item = (usize, &str)> {
    let mut depth = 0usize;
    clause.iter().enumerate().filter_map(move |(at, token)| {
        match token.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            token if depth == 0 => return Some((at, token)),
            _ => {}
        }
        None
    })
}

/// The conditions that must every one hold for `clause` to: none of them when it is one or another (`OR`), or part of it
/// is written elsewhere.
fn conditions(clause: &[String]) -> Vec<&[String]> {
    if let [open, inner @ .., close] = clause
        && open == "("
        && close == ")"
        && closes_last(clause)
    {
        return conditions(inner);
    }
    // `format!`'s `{more}` may be anything, a closing parenthesis and an `OR` included, wherever it stands.
    let put_in = clause.iter().any(|token| token == "{");
    if put_in || top(clause).any(|(_, token)| matches!(token, "or" | NOT_WRITTEN_HERE)) {
        return Vec::new();
    }
    let (mut out, mut from, mut between) = (Vec::new(), 0, false);
    for (at, token) in top(clause) {
        match token {
            "between" => between = true,
            "and" if between => between = false,
            "and" => {
                out.push(clause.get(from..at).unwrap_or_default());
                from = at + 1;
            }
            _ => {}
        }
    }
    let last = clause.get(from..).unwrap_or_default();
    if out.is_empty() {
        return vec![last];
    }
    out.push(last);
    out.into_iter().flat_map(conditions).collect()
}

/// Whether the parenthesis `clause` opens with is the one it ends with.
fn closes_last(clause: &[String]) -> bool {
    let mut depth = 0usize;
    for (at, token) in clause.iter().enumerate() {
        match token.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return at + 1 == clause.len();
        }
    }
    false
}

/// The column of the row called `names` that `condition` holds to what the caller gave: `team = $1`, `$1 = b.team`,
/// `id = ANY($1)`, or, in an upsert, `billing.team = EXCLUDED.team`.
fn held_column(condition: &[String], names: &[&str]) -> Option<String> {
    let equals = condition.iter().position(|token| token == "=")?;
    let (left, right) = (condition.get(..equals)?, condition.get(equals + 1..)?);
    let column = |side: &[String]| match side {
        [column] if is_name(column) => Some(column.clone()),
        [name, dot, column] if dot == "." && names.contains(&name.as_str()) => Some(column.clone()),
        _ => None,
    };
    let (column, value) = match (column(left), column(right)) {
        (Some(column), None) => (column, right),
        (None, Some(column)) => (column, left),
        _ => return None,
    };
    let is = |tokens: &[String], words: [&str; 3]| tokens.iter().map(String::as_str).eq(words);
    let given = match uncast(value) {
        [one] => one.starts_with('$'),
        [any, open, list @ .., close] if any == "any" && open == "(" && close == ")" => {
            matches!(uncast(list), [one] if one.starts_with('$'))
        }
        value => is(value, ["excluded", ".", &column]),
    };
    given.then_some(column)
}

/// `value` without the type it is cast to: `$1` of `$1::text[]`.
fn uncast(value: &[String]) -> &[String] {
    match value {
        [value @ .., cast, _] | [value @ .., cast, _, _, _] if cast == "::" => value,
        _ => value,
    }
}

/// Whether a column says whose a row is.
pub(super) fn is_team(column: &str) -> bool {
    matches!(column, "team" | "team_id")
}

/// Keeps in `tables` the ones a migration gives a `team` column to; what it cannot read, in words.
pub(super) fn read_migration(text: &str, tables: &mut BTreeSet<String>) -> Vec<String> {
    let read = tokens(text);
    let sql = Sql(&read);
    let mut unread = Vec::new();
    for at in 0..read.len() {
        if sql.at(at) != "table" {
            continue;
        }
        let skip = |words: &[&str]| {
            let after = at + 1;
            let there = words.iter().enumerate().all(|(n, word)| sql.at(after + n) == *word);
            after + if there { words.len() } else { 0 }
        };
        let made = (1..=2).any(|back| at.checked_sub(back).is_some_and(|at| sql.at(at) == "create"));
        if made {
            let (table, _, after) = sql.table(skip(&["if", "not", "exists"]));
            let columns = sql.0.get(after..).unwrap_or_default();
            let copies =
                column_starts(columns).any(|entry| entry == "like") || sql.next("inherits", after).is_some();
            if columns.first().is_none_or(|open| open != "(") || copies {
                unread.push(format!("CREATE TABLE {table} from another table"));
            }
            if column_starts(columns).any(is_team) {
                tables.insert(table);
            }
        } else if at.checked_sub(1).is_some_and(|at| sql.at(at) == "alter") {
            let (table, _, _) = sql.table(skip(&["if", "exists"]));
            let end = sql.next("", at).unwrap_or(at);
            let actions = sql.0.get(at..end).unwrap_or_default();
            if actions.windows(2).any(|pair| {
                matches!(pair, [before, column]
                    if is_team(column) && matches!(before.as_str(), "add" | "column" | "exists" | "to"))
            }) {
                tables.insert(table.clone());
            }
            if let Some(to) = actions.windows(3).find_map(|words| match words {
                [rename, to, name] if rename == "rename" && to == "to" => Some(name),
                _ => None,
            }) && tables.contains(&table)
            {
                tables.insert(to.clone());
            }
        }
    }
    unread
}

/// The first word of each column (or constraint) in the parentheses `columns` opens with.
fn column_starts(columns: &[String]) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    let mut ended = false;
    columns.iter().enumerate().filter_map(move |(at, token)| {
        let starts = depth == 1
            && !ended
            && matches!(columns.get(at.wrapping_sub(1)), Some(b) if b == "(" || b == ",");
        match token.as_str() {
            "(" => depth += 1,
            ")" => {
                depth = depth.saturating_sub(1);
                ended |= depth == 0;
            }
            _ => {}
        }
        (starts && is_name(token)).then_some(token.as_str())
    })
}
