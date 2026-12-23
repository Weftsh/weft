//! A row with an end is of no use past it, and nobody has to come back for it to go: each column that names an end says
//! here what takes its rows away, or why they stay.

use std::collections::BTreeSet;

use super::MIGRATIONS;

enum Past {
    /// This statement, in this crate, takes every row past its end, whoever's it is: it names no owner.
    Goes(&'static str),
    /// Its rows stay, for this reason.
    Stays(&'static str),
}

const ENDS: [(&str, &str, Past); 12] = [
    (
        "alert_addresses",
        "token_until",
        Past::Stays("the address is the team's; only the mail's link to confirm it ends"),
    ),
    (
        "api_tokens",
        "expires_at",
        Past::Stays("`weft tokens list` says which of a team's tokens ran out, and when"),
    ),
    ("api_tokens", "personal_expires_at", Past::Stays("the same row's, for a person's token")),
    ("background_jobs", "lease_until", Past::Stays("a job whose lease ran out is delivered again")),
    ("challenges", "until", Past::Goes("DELETE FROM challenges WHERE until <= $1")),
    ("idempotency_keys", "taken_at", Past::Goes("DELETE FROM idempotency_keys WHERE taken_at < $1")),
    ("jobs", "lease_until", Past::Stays("a build whose lease ran out is claimed again")),
    ("marketplace_services", "work_until", Past::Stays("a service whose work ran out is free for the next")),
    ("sessions", "until", Past::Goes("DELETE FROM sessions WHERE until <= $1")),
    (
        "share_links",
        "expires_at",
        Past::Stays("the team's links are listed with who made each and when it ends"),
    ),
    ("stripe_events", "lease_until", Past::Stays("an event whose lease ran out is handled again")),
    ("webhook_deliveries", "lease_until", Past::Stays("a delivery whose lease ran out is sent again")),
];

/// The columns of every table whose name says that a row ends: `until`, `expires_at`, and what ends in one of them.
fn ends() -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for (_, _, sql) in MIGRATIONS {
        let sql: String =
            sql.lines().map(|line| line.split("--").next().unwrap_or("")).collect::<Vec<_>>().join(" ");
        for statement in sql.split(';') {
            let words: Vec<&str> = statement
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty())
                .collect();
            let table = match words.as_slice() {
                ["CREATE", "TABLE", "IF", "NOT", "EXISTS", table, ..] | [_, "TABLE", table, ..] => *table,
                _ => continue,
            };
            for word in &words {
                if ["until", "expires_at"]
                    .iter()
                    .any(|end| *word == *end || word.ends_with(&format!("_{end}")))
                {
                    found.insert((table.to_owned(), (*word).to_owned()));
                }
            }
        }
    }
    found
}

#[test]
fn every_row_with_an_end_is_taken_away_past_it_or_says_why_it_stays() {
    let listed: BTreeSet<(String, String)> =
        ENDS.iter().map(|(table, column, _)| ((*table).to_owned(), (*column).to_owned())).collect();
    let unsaid: Vec<_> = ends().difference(&listed).cloned().collect();
    assert!(unsaid.is_empty(), "say in ENDS what takes these rows away, or why they stay: {unsaid:?}");
    let sources: String = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| !path.to_string_lossy().ends_with("_tests.rs"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    for (table, column, past) in ENDS {
        match past {
            Past::Goes(sweep) => assert!(sources.contains(sweep), "{table}.{column}: nothing runs `{sweep}`"),
            Past::Stays(why) => assert!(!why.is_empty()),
        }
    }
}
