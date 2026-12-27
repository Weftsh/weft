//! Every query that reads a whole table of the control plane's is listed here, with who asks for it. Two pages anyone may
//! open once read every team's projects to find one, so a visitor with no account could keep Postgres and every core
//! busy with requests that each cost as much as everybody's data. A query with nothing bound to it reads for all: it is
//! refused until it is listed, which is when somebody asks who can make it run. And a project looked up by its name is
//! looked up in a team: two teams may both have a `shop` (decision 0195), and the operator once took down whichever came
//! first.

use super::{Code, line_of};
use crate::team_sql::parse::tokens;
use crate::team_sql::rust::{code_only, written};

const ADAPTER: &str = "crates/adapters/postgres/src/";

/// A query for every row: its file under [`ADAPTER`], the function it is in, and who asks and why it is every row.
type Listed = (&'static str, &'static str, &'static str);

const LISTED: &[Listed] = &[
    ("abuse.rs", "open_reports", "the operator, every open report"),
    ("abuse.rs", "taken_down", "each pass and routing table, the few projects down"),
    ("billing.rs", "billings", "the hosted plan's pass, every half minute"),
    ("bypass.rs", "all", "tests alone: a request reads its own projects'"),
    ("clouds.rs", "teams", "the autoscaler's pass"),
    ("domains.rs", "all", "the names' pass"),
    ("edges.rs", "edges", "the edge's pass and the uptime pass"),
    (
        "edges.rs",
        "addresses_asked",
        "the edge's pass: what a provider was asked and has not settled, few at once",
    ),
    (
        "figures.rs",
        "figures_owed",
        "the moves' pass alone: the apps with more set aside than they need, few at once",
    ),
    ("migrate.rs", "apply", "a start of the control plane: a row for each migration"),
    ("moves.rs", "moving", "members, agents and passes: the moves in flight, few at once"),
    ("pool.rs", "placements", "members, agents and passes: a row for each app that runs"),
    (
        "projects.rs",
        "all",
        "the names', moves', autoscaler's, uptime, reputation and gone builds' passes, and the operator",
    ),
    ("rollouts.rs", "current", "agents and the operator: a row for each server"),
    (
        "storage.rs",
        "connected",
        "the pass over gone previews' builds, every ten minutes: a name for each team's bucket",
    ),
    ("spreads.rs", "spreads", "members, agents and passes: a row for each app on more than one server"),
];

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    let adapter = || code.iter().filter(|(file, _)| file.starts_with(ADAPTER) && file.ends_with(".rs"));
    let whole: Vec<(&str, Whole)> = adapter()
        .flat_map(|(file, text)| whole_reads(text).into_iter().map(move |read| (file.as_str(), read)))
        .collect();
    let unlisted = whole.iter().filter(|(file, read)| !LISTED.iter().any(|listed| is(listed, file, read)));
    let mut found: Vec<String> = unlisted
        .map(|(file, Whole { line, within })| {
            format!(
                "{file}:{line}: `{within}` reads every row for whoever asks: look up what is asked for by a key, or \
                 list it in xtask/src/security/whole_tables.rs with who may ask"
            )
        })
        .collect();
    for (file, text) in adapter().filter(|(_, text)| text.contains("projects")) {
        found.extend(written(text).literals.iter().filter(|sql| by_name_alone(sql)).map(|sql| {
            let sql: String = sql.chars().take(80).collect();
            format!(
                "{file}: `{sql}` finds a project by its name alone, and two teams may both have it (decision 0195): \
                 bind the team too"
            )
        }));
    }
    let gone = LISTED.iter().filter(|listed| !whole.iter().any(|(file, read)| is(listed, file, read)));
    found.extend(gone.map(|(file, within, _)| {
        format!(
            "xtask/src/security/whole_tables.rs lists `{within}` in {file}, which reads every row no more"
        )
    }));
    found
}

fn is((listed, within, _): &Listed, file: &str, read: &Whole) -> bool {
    file.strip_prefix(ADAPTER) == Some(listed) && read.within == *within
}

/// A query with nothing bound to it that takes every row it finds, not the first alone.
struct Whole {
    line: usize,
    /// The function it is in.
    within: String,
}

fn whole_reads(text: &str) -> Vec<Whole> {
    if !text.contains("query") {
        return Vec::new();
    }
    // What a comment or a string says runs nothing and binds nothing.
    let code = code_only(text);
    let starts = code.match_indices("query").map(|(at, _)| at);
    let whole = starts.filter(|at| {
        let query = query_at(&code, *at);
        let many = [".fetch_all(", ".fetch(", ".fetch_many("].iter().any(|fetch| query.contains(fetch));
        many && ![".bind(", ".bind_all("].iter().any(|bind| query.contains(bind))
    });
    let within = |at: usize| {
        let before = code.get(..at).unwrap_or_default();
        let (_, named) = before.rsplit_once("fn ").unwrap_or_default();
        named.chars().take_while(|c| is_word(*c)).collect()
    };
    whole.map(|at| Whole { line: line_of(&code, at), within: within(at) }).collect()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The query of sqlx's (`query`, `query_as::<..>`, `query_scalar!`) that starts at `at` in `code`, all that is called on
/// it with it and no white space in it, or nothing where none starts: another word, or one that is not called.
fn query_at(code: &str, at: usize) -> String {
    let (before, rest) = code.split_at(at);
    let name = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
    let (name, called) = rest.split_at(name);
    let known = matches!(name, "query" | "query_as" | "query_scalar" | "query_with" | "query_as_with");
    if !known || before.ends_with(is_word) || !["(", "!", "::<"].iter().any(|call| called.starts_with(call)) {
        return String::new();
    }
    // To the end of the expression: past its brackets, what separates it from the next, or closes what it is in. The
    // commas of the types it names come before its first bracket.
    let from = called.find('(').unwrap_or(called.len());
    let mut depth = 0u32;
    let mut query = String::new();
    for c in called.get(from..).unwrap_or_default().chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' | ';' | ',' if depth == 0 => break,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if !c.is_whitespace() {
            query.push(c);
        }
    }
    query
}

/// Whether a statement picks projects by a name it is given and holds them to no team: `name = $1`, where nothing says
/// `team = $2` or where either would do.
fn by_name_alone(sql: &str) -> bool {
    let sql = tokens(sql);
    let at = |at: usize| sql.get(at).map_or("", String::as_str);
    let of_projects =
        (0..sql.len()).any(|i| matches!(at(i), "from" | "join" | ",") && at(i + 1) == "projects");
    let Some(filter) = sql.iter().position(|token| token == "where") else { return false };
    let given = |column: &str| {
        (filter..sql.len()).filter(|i| at(*i) == column).any(|i| {
            // `lower(name) = $1` is by its name too, and `$1 = p.name`.
            let after = (i + 1..sql.len()).find(|i| at(*i) != ")").unwrap_or(sql.len());
            let start = if at(i.saturating_sub(1)) == "." { i.saturating_sub(2) } else { i };
            let first = |i: usize| at(i).starts_with('$') || matches!(at(i), "any" | "(");
            let after_it = matches!(at(after), "=" | "in" | "like" | "ilike") && first(after + 1);
            after_it || (at(start.saturating_sub(1)) == "=" && at(start.saturating_sub(2)).starts_with('$'))
        })
    };
    let either = sql.iter().skip(filter).any(|token| token == "or");
    of_projects && given("name") && (either || !given("team"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(file: &str, body: &str) -> Vec<String> {
        let mut found = shape(&[(format!("{ADAPTER}{file}"), body.to_owned())]);
        found.retain(|problem| !problem.starts_with("xtask/"));
        found
    }

    /// As the two pages anyone may open once found a project.
    const BY_SCOPE: &str = "    async fn by_scope(&self, scope: &str) -> Result<Option<Project>, Error> {\n        \
         let rows: Vec<PgRow> = sqlx::query(concat!(\"SELECT \", columns!(), \" FROM projects\"))\n            \
         .fetch_all(&self.pool)\n            .await?;\n        Ok(None)\n    }\n";

    #[test]
    fn refuses_a_read_of_every_row_nobody_listed() {
        let found = asked("projects.rs", BY_SCOPE);
        assert!(found[0].contains("projects.rs:2: `by_scope` reads every row"), "{found:?}");
        let keyed = BY_SCOPE.replace(".fetch_all(", ".bind(ids).fetch_all(");
        assert!(asked("projects.rs", &keyed).is_empty());
        let one = BY_SCOPE.replace("fetch_all", "fetch_optional");
        assert!(asked("projects.rs", &one).is_empty(), "one row at most");
        assert!(asked("projects.rs", &BY_SCOPE.replace("by_scope", "all")).is_empty(), "listed");
        assert_eq!(asked("jobs.rs", &BY_SCOPE.replace("by_scope", "all")).len(), 1, "listed in another file");
    }

    #[test]
    fn a_read_of_every_row_hides_behind_no_comment_string_or_layout() {
        for hidden in [
            BY_SCOPE.replace("\"))", "\")) // once .bind(scope); it's \"gone"),
            BY_SCOPE.replace("\"))", "\"))/* ; .bind(scope) */"),
            BY_SCOPE.replace(" FROM projects", " FROM projects -- .bind(a); \\\""),
            BY_SCOPE.replace(".fetch_all(", ".fetch_all (").replace("sqlx::query(", "query("),
            BY_SCOPE.replace("query(", "query_as::<_, (String, String)>("),
            BY_SCOPE.replace("fetch_all(", "fetch("),
        ] {
            assert_eq!(asked("projects.rs", &hidden).len(), 1, "{hidden}");
        }
        let arms = "fn f() {\n    match by {\n        All => query(\"a\").fetch_all(pool),\n        \
                    One(id) => query(\"b\").bind(id).fetch_all(pool),\n    }\n}\n";
        assert_eq!(asked("projects.rs", arms).len(), 1, "what the next arm binds is not this one's");
        let said = "// sqlx::query(\"SELECT id FROM projects\").fetch_all(pool)\nfn f() { my_query(a).fetch_all(b) }\n";
        assert!(asked("projects.rs", said).is_empty(), "no query of sqlx's");
    }

    #[test]
    fn refuses_a_project_found_by_its_name_alone() {
        let refused = |sql: &str| {
            let found = asked("projects.rs", &format!("const NAMED: &str = \"{sql}\";\n"));
            found.iter().any(|problem| problem.contains("finds a project by its name alone"))
        };
        for alone in [
            "SELECT id FROM projects WHERE name = $1",
            "select id from projects\n where name=$1 limit 1",
            "SELECT p.id FROM projects p WHERE $1 = p.name ORDER BY p.team",
            "SELECT id FROM projects WHERE lower(name) = $1",
            "SELECT id FROM projects WHERE name = ANY($1)",
            "SELECT id FROM projects WHERE team = $2 OR name = $1",
            "SELECT id FROM projects WHERE name = $1 -- AND team = $2",
            "SELECT s.id FROM servers s JOIN projects ON true WHERE projects.name = $1",
        ] {
            assert!(refused(alone), "{alone}");
        }
        for held in [
            "SELECT id FROM projects WHERE team = $1 AND name = $2 FOR UPDATE",
            "SELECT id, name FROM projects WHERE id = $1 ORDER BY name",
            "SELECT 1 FROM projects WHERE projects.team = gone.team AND projects.name = gone.name",
            "SELECT id FROM servers WHERE name = $1",
        ] {
            assert!(!refused(held), "{held}");
        }
    }

    #[test]
    fn refuses_a_listed_read_that_is_gone() {
        assert_eq!(shape(&[]).len(), LISTED.len());
    }
}
