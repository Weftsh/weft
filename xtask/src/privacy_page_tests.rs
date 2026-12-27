use std::path::Path;

use super::{ANALYTICS_ID, LOG_LINES, PAGE, REFERRAL, SOURCE, function, problems, value};
use crate::scan::{Strings, at_the_edges};

const PAGE_ROWS: &str = r#"
    { name: "Sign-in sessions", period: "12 hours" },
    { name: "App logs", period: "The newest 5,000 lines of each project" },
    { name: "Build output", period: "The newest 50 builds of each project" },
    { name: "Performance numbers", period: "24 hours" },
    { name: "Outage history", period: "30 days" },
    { name: "PostHog data", period: "12 months" },
  "If you follow somebody's referral link, a cookie remembers their code for 90 days.",
  "We remember where you first came from for 90 days.",
  "We also send PostHog the actions a team takes in Weft, under an ID that does not say who the team is.",
  "They name your team by that same ID and can hold a project's ID.",
"#;
const COOKIE: &str = "document.cookie = `${name}=${value};path=/;max-age=${60 * 60 * 24 * 90};samesite=lax`;";

const MAKES_THE_ID: &str = r#"
impl AnalyticsKey {
    /// `anon_` and 24 hexadecimal characters.
    pub(crate) fn id_of(&self, team: &TeamId) -> AnalyticsId {
        let digest = sha256_hex(format!("{}{team}", self.0).as_bytes());
        let first = digest.get(..24).and_then(|first| u128::from_str_radix(first, 16).ok());
        AnalyticsId::new(first.unwrap_or_default())
    }
}

impl<S: Stores> AppState<S> {
    pub(crate) fn analytics_id(&self, team: &TeamId) -> AnalyticsId {
        self.database.analytics_key.id_of(team)
    }
}
"#;
const NAMES_BY_THE_ID: &str = r#"
impl Kept {
    /// What may leave of `line`, with its team under the id PostHog knows it by.
    fn leaving(&self, mut line: LogLine) -> LeavingLine {
        for (name, value) in &mut line.fields {
            if name == "team"
                && let (Some(key), FieldValue::Text(team)) = (&self.teams, value)
                && let Ok(own) = TeamId::parse(team)
            {
                *team = key.id_of(&own).to_string();
            }
        }
        line.leaving()
    }
}
"#;

/// The tree as it was when the page was written, with `changed` in place of one file.
fn read(changed: (&str, Option<&str>)) -> impl Fn(&str) -> Option<String> {
    move |file| {
        if file == changed.0 {
            return changed.1.map(str::to_owned);
        }
        let text = match file {
            PAGE => PAGE_ROWS,
            REFERRAL => COOKIE,
            SOURCE => "const KEPT_DAYS: number = 90;",
            ANALYTICS_ID => MAKES_THE_ID,
            LOG_LINES => NAMES_BY_THE_ID,
            "crates/domain/src/session.rs" => {
                "pub const SESSION_LENGTH: Duration = Duration::from_secs(12 * 60 * 60);"
            }
            "crates/domain/src/uptime.rs" => {
                "pub const KEPT_OUTAGES: Duration = Duration::from_secs(30 * 24 * 3600);"
            }
            "crates/ports/src/logs.rs" => {
                "pub const KEPT_LOG_LINES: usize = 5_000;\npub const KEPT_BUILDS: usize = 50;\n"
            }
            "crates/ports/src/metrics.rs" => "pub const KEPT_METRIC_MINUTES: u64 = 24 * 60;",
            _ => return None,
        };
        Some(text.to_owned())
    }
}

fn with(file: &str, text: &str) -> Vec<String> {
    problems(read((file, Some(text))))
}

#[test]
fn passes_a_page_that_says_what_the_code_keeps() {
    assert_eq!(problems(read(("", None))), Vec::<String>::new());
}

/// The page as it is, against the code as it is.
#[test]
fn passes_the_repository() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(super::shape(&root), Vec::<String>::new());
}

#[test]
fn refuses_a_constant_that_changed_while_the_page_did_not() {
    for (file, text, name, says) in [
        (
            "crates/domain/src/session.rs",
            "pub const SESSION_LENGTH: Duration = Duration::from_secs(7 * 24 * 60 * 60);",
            "SESSION_LENGTH",
            "168 hours",
        ),
        (
            "crates/ports/src/logs.rs",
            "pub const KEPT_LOG_LINES: usize = 1_250_000;\npub const KEPT_BUILDS: usize = 50;",
            "KEPT_LOG_LINES",
            "The newest 1,250,000 lines of each project",
        ),
        (
            "crates/ports/src/logs.rs",
            "pub const KEPT_LOG_LINES: usize = 5_000;\npub const KEPT_BUILDS: usize = 20;",
            "KEPT_BUILDS",
            "The newest 20 builds of each project",
        ),
        (
            "crates/ports/src/metrics.rs",
            "pub const KEPT_METRIC_MINUTES: u64 = 48 * 60;",
            "KEPT_METRIC_MINUTES",
            "48 hours",
        ),
        (
            "crates/domain/src/uptime.rs",
            "pub const KEPT_OUTAGES: Duration = Duration::from_secs(90 * 24 * 3600);",
            "KEPT_OUTAGES",
            "90 days",
        ),
        (REFERRAL, "`max-age=${60 * 60 * 24 * 30};samesite=lax`", "weft_ref", "30 days"),
        (SOURCE, "const KEPT_DAYS: number = 365;", "KEPT_DAYS", "365 days"),
    ] {
        let found = with(file, text);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert!(found[0].contains(name) && found[0].contains(says), "{found:?}");
    }
}

#[test]
fn refuses_a_page_that_changed_while_the_code_did_not() {
    let found = with(PAGE, &PAGE_ROWS.replace("12 hours", "12 days"));
    assert_eq!(found.len(), 1, "{found:?}");
    let found = with(PAGE, &PAGE_ROWS.replace("code for 90 days", "code for 9 days"));
    assert_eq!(found.len(), 1, "{found:?}");
    let found = with(PAGE, &PAGE_ROWS.replace("from for 90 days", "from for 9 days"));
    assert_eq!(found.len(), 1, "{found:?}");
    // A row that is only a comment is one nobody reads.
    let found = with(PAGE, &PAGE_ROWS.replace("    { name: \"App", "    // { name: \"App"));
    assert_eq!(found.len(), 1, "{found:?}");
}

/// The page said for a day that the id can hold a GitHub username, after it no longer could (#1095). The other way round is
/// the one that misleads: the id says who the team is again, and the page still says that it does not.
#[test]
fn refuses_a_team_sent_by_name_while_the_page_says_it_is_not() {
    for (file, text, was, is) in [
        // The id as it was before #988: the team's own, which holds a login.
        (ANALYTICS_ID, MAKES_THE_ID, "self.database.analytics_key.id_of(team)", "team.to_string()"),
        // Made without the key, anybody can try every login.
        (ANALYTICS_ID, MAKES_THE_ID, r#"format!("{}{team}", self.0)"#, r#"format!("{team}")"#),
        (ANALYTICS_ID, MAKES_THE_ID, "digest.get(..24)", "team.as_str().get(..24)"),
        (
            ANALYTICS_ID,
            MAKES_THE_ID,
            "let digest",
            "if team.is_shared() { return team.to_string(); }\n        let digest",
        ),
        // A line as it was before #1070: its team as it was written.
        (LOG_LINES, NAMES_BY_THE_ID, "*team = key.id_of(&own).to_string();", ""),
        (
            LOG_LINES,
            NAMES_BY_THE_ID,
            "*team = key.id_of(&own).to_string();",
            "// *team = key.id_of(&own).to_string();",
        ),
        (LOG_LINES, NAMES_BY_THE_ID, r#"name == "team""#, r#"name == "teams""#),
    ] {
        assert!(text.contains(was), "{was}");
        let found = with(file, &text.replace(was, is));
        assert_eq!(found.len(), 1, "{is}: {found:?}");
        assert!(found[0].contains(file) && found[0].contains(PAGE), "{found:?}");
    }
}

#[test]
fn refuses_a_page_that_no_longer_says_what_a_team_is_sent_as() {
    let old = PAGE_ROWS.replace("under an ID that does not say who the team is.", "under a team ID.");
    let found = with(PAGE, &old);
    assert_eq!(found.len(), 1, "{found:?}");
    let old = PAGE_ROWS.replace("They name your team by that same ID", "They can name your team and project");
    let found = with(PAGE, &old);
    assert_eq!(found.len(), 1, "{found:?}");
}

/// How rustfmt breaks a line and what a comment says change nothing that is sent.
#[test]
fn passes_code_that_is_only_laid_out_anew() {
    let anew = MAKES_THE_ID.replace("let digest = ", "// The key first.\n        let digest =\n            ");
    assert_eq!(with(ANALYTICS_ID, &anew), Vec::<String>::new());
}

#[test]
fn refuses_what_it_cannot_read() {
    for (file, text) in [
        ("crates/domain/src/session.rs", "pub const SESSION_LENGTH: Duration = lasting();"),
        ("crates/domain/src/session.rs", "pub const SESSION_LENGTH: Duration = Duration::from_mins(720);"),
        ("crates/domain/src/session.rs", "pub const SESSION_LENGTH: Duration = Duration::from_secs(5_000);"),
        ("crates/domain/src/session.rs", "pub const SESSION_LENGTHS: Duration = Duration::from_secs(43200);"),
        ("crates/ports/src/metrics.rs", "pub const KEPT_METRIC_MINUTES: u64 = 0;"),
        (REFERRAL, "`${name};path=/`"),
        (SOURCE, "const KEPT_DAYS: number = lasting();"),
        (REFERRAL, "`max-age=${60 * 60 * 24 * 90};` + `max-age=${60};`"),
        (LOG_LINES, "fn leaves(&self) {}"),
        (LOG_LINES, "    fn leaving(&self, mut line: LogLine) -> LeavingLine {"),
        (LOG_LINES, &NAMES_BY_THE_ID.repeat(2)),
    ] {
        assert_eq!(with(file, text).len(), 1, "{text}");
    }
    for (file, facts) in [
        ("crates/ports/src/logs.rs", 2),
        ("crates/ports/src/metrics.rs", 1),
        (REFERRAL, 1),
        (SOURCE, 1),
        (ANALYTICS_ID, 2),
        (LOG_LINES, 1),
        (PAGE, 1),
    ] {
        assert_eq!(problems(read((file, None))).len(), facts, "{file}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    let bad = "pub const KEPT_METRIC_MINUTES: u64 = 48 * 60;";
    at_the_edges(bad, Strings::Skipped, |text| value(text, "KEPT_METRIC_MINUTES") == Some(48 * 60));
    let bad = "fn id_of(&self) -> String {\n    self.0.clone()\n}";
    let read = Strings::Read("what an id is made of stands in a string");
    at_the_edges(bad, read, |text| function(text, "id_of").is_some());
}
