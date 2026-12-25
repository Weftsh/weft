use super::{has_steps, numbered};
use crate::scan::{Strings, at_the_edges};

/// As `project_deletion.rs` had it until #913.
const AS_IT_WAS: &str = "    while since.elapsed() < std::time::Duration::from_secs(10) {";

#[test]
fn refuses_a_limit_written_as_a_number() {
    for wait in [
        AS_IT_WAS,
        // The rest as #923 found them.
        r#"assert!(since.elapsed() < Duration::from_secs(10), "the router saw {busiest} in flight at most");"#,
        "|| since.elapsed() > Duration::from_secs(60)",
        "let deadline = std::time::Instant::now() + Duration::from_secs(5);",
        "match tokio::time::timeout(Duration::from_secs(5), tls.read_to_end(&mut answer)).await {",
        "tokio::time::timeout(std::time::Duration::from_secs(10), sent)",
        ".timeout_global(Some(Duration::from_secs(10)))",
        "while refused.elapsed() < Duration::from_millis(500) {",
        // As the next one may be written.
        "since.elapsed() >= Duration::from_millis(2_000)",
        "since.elapsed() <= Duration::from_secs(2 * 60)",
        "Instant::now() + 2 * Duration::from_secs(10)",
        "hears.recv_timeout(Duration::from_secs(10))",
        // After a keyword, which is no part of the name (the review of #974).
        "match timeout(Duration::from_secs(5), sent).await {",
        "return timeout(Duration::from_secs(5), sent).await;",
        "return Instant::now() + Duration::from_secs(5);",
        // A number that says its type.
        "since.elapsed() < Duration::from_secs(10_u64)",
        "timeout(Duration::from_millis(500u64 * 4), sent)",
    ] {
        assert_eq!(numbered(wait), [1], "{wait}");
    }
}

#[test]
fn finds_one_over_several_lines_and_says_which() {
    let text = "fn a() {}\nlet by = Instant::now()\n    + Duration::from_secs(\n        5,\n    );\n";
    assert_eq!(numbered(text), [3]);
    let two =
        "timeout(\n    Duration::from_secs(5),\n    sent,\n);\ntimeout(Duration::from_secs(5), sent);\n";
    assert_eq!(numbered(two), [2, 5]);
    assert_eq!(numbered("return\n    timeout(\n        Duration::from_secs(5), sent);\n"), [3]);
}

#[test]
fn accepts_a_limit_with_a_name_and_a_time_that_is_no_limit() {
    for fine in [
        "while since.elapsed() < ANSWERED_WITHIN {",
        "let deadline = Instant::now() + 2 * ANSWERED_WITHIN;",
        "tokio::time::timeout(ANSWERED_WITHIN, answered).await",
        ".timeout_global(Some(ANSWERED_WITHIN))",
        "while refused.elapsed() < WATCHED { Duration::from_secs(1); }",
        "tokio::time::sleep(Duration::from_millis(20)).await;",
        "clock.advance(Duration::from_secs(31 * 60));",
        "timeout(Duration::from_secs(seconds), sent)",
        "timeout(Duration::from_secs(2 * seconds), sent)",
        "timeout(Duration::from_secs(_u64), sent)",
        "agent.build_timeout(Duration::from_secs(5))",
        "return build_timeout(Duration::from_secs(5));",
        "const ANSWERED_WITHIN: Duration = Duration::from_secs(60);",
    ] {
        assert!(numbered(fine).is_empty(), "{fine}");
    }
}

#[test]
fn is_not_misled_by_a_quote_a_comment_or_a_string() {
    at_the_edges(AS_IT_WAS, Strings::Skipped, |text| !numbered(text).is_empty());
}

#[test]
fn reads_the_step_files_and_not_their_tests() {
    assert!(has_steps("crates/features/src/steps/replicas.rs"));
    for other in
        ["crates/features/src/steps/https_tests.rs", "crates/features/src/world.rs", "xtask/src/shake.rs"]
    {
        assert!(!has_steps(other), "{other}");
    }
}
