use std::path::Path;

use super::{PAGE, REFERRAL, SOURCE, problems, value};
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
"#;
const COOKIE: &str = "document.cookie = `${name}=${value};path=/;max-age=${60 * 60 * 24 * 90};samesite=lax`;";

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
    ] {
        assert_eq!(with(file, text).len(), 1, "{text}");
    }
    for (file, facts) in [
        ("crates/ports/src/logs.rs", 2),
        ("crates/ports/src/metrics.rs", 1),
        (REFERRAL, 1),
        (SOURCE, 1),
        (PAGE, 1),
    ] {
        assert_eq!(problems(read((file, None))).len(), facts, "{file}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    let bad = "pub const KEPT_METRIC_MINUTES: u64 = 48 * 60;";
    at_the_edges(bad, Strings::Skipped, |text| value(text, "KEPT_METRIC_MINUTES") == Some(48 * 60));
}
