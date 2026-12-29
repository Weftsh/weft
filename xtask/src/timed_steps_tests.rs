use super::problems;

const DASHBOARD: &str = "specs/features/dashboard/projects.feature";

/// The steps of the feature file `file`, which holds `text`, that are refused.
fn steps(file: &str, text: &str) -> Vec<String> {
    let step = |said: String| {
        let said = said.strip_prefix(&format!("{file}: the step `"))?;
        let end = said
            .find("` begins with how long the test waits")
            .or_else(|| said.find("` expects words for"))?;
        Some(said[..end].to_owned())
    };
    problems(file, text).into_iter().map(|said| step(said).expect("names the file and the step")).collect()
}

fn timed(text: &str) -> Vec<String> {
    steps("specs/features/builds.feature", text)
}

fn feature(lines: &str) -> String {
    format!("Feature: F\n\n  Scenario: S\n    Given a server\n    When it connects\n{lines}\n")
}

/// The step lines `lines`, in a scenario of a feature file, that are refused.
fn refused(lines: &str) -> Vec<String> {
    timed(&feature(lines))
}

#[test]
fn refuses_a_step_that_begins_with_how_long_the_test_waits() {
    // The first two as `agent-updates.feature` had them, the third as `builds.feature` had it.
    for step in [
        r#"within 10 seconds it has taken release "1.4.0" and stopped for it to start"#,
        r#"within 10 seconds `weft agents rollout` says it halted because a server "is not signed with Weft's release key""#,
        r#"within 3 seconds the router serves "hello" at "shop.weft.test/""#,
        "within 1 second it stops",
        "within ten seconds, it stops",
    ] {
        for word in ["Then", "And", "But"] {
            assert_eq!(refused(&format!("    {word} {step}")), [step], "{word}");
        }
    }
}

#[test]
fn refuses_one_whose_number_stands_in_the_examples_or_that_comes_first_for_all() {
    let outline = "Feature: F\n  Scenario Outline: S\n    Then within <n> seconds it stops\n\n    Examples:\n      | n |\n      | 5 |\n";
    assert_eq!(timed(outline), ["within 5 seconds it stops"]);
    let step = "    And within 5 seconds it runs\n";
    let shared = format!(
        "Feature: F\n  Background:\n    Given a server\n{step}\n  Scenario: S\n    Then a\n\n  Scenario: T\n    Then b\n"
    );
    assert_eq!(timed(&shared), ["within 5 seconds it runs"]);
}

#[test]
fn accepts_seconds_that_are_what_the_scenario_is_about() {
    // The first two as `domains.feature` has them, the third as `site/tools.feature` has it.
    for line in [
        r#"    And DNS gives no answer for "_weft.www.shop.example": "the resolver did not answer within 2 seconds""#,
        r#"    Then the command fails with exit code 7 saying "the resolver did not answer within 2 seconds""#,
        r#"    And the check asks "https://shop.example.com/health" for 200 within 5 seconds"#,
        "    Then within the project nothing changed for 10 seconds",
        "    # Then within 10 seconds it stops",
        "    Then it prints:\n      \"\"\"\n      Then within 10 seconds it stops\n      \"\"\"",
    ] {
        assert!(refused(line).is_empty(), "{line}");
    }
}

#[test]
fn refuses_a_dashboard_step_that_expects_words_over_within_seconds() {
    // The first as `projects.feature` had it, the second as `settings.feature` had it.
    for step in [
        r#"the project "off-shop" says "just now""#,
        r#"the line "Production key" says "Rotated by octocat just now. Production holds a key rotated since""#,
        r#"the row says "5 seconds ago""#,
        r#"the row says "called 1 second ago.""#,
        r#"the row says "a few seconds ago""#,
        r#"the row says "Just now""#,
        r#"the row says "the \"web\" app stopped \"just now\"""#,
        // A `{string}` takes single quotes too, and may begin the step.
        "the row says 'just now'",
        "the row says '5 seconds ago'",
        "the row says 'Just now'",
        r"the row says 'the \'web\' app stopped just now'",
        "'just now' is on the row",
        r#"the servers' row "web" says 'just now'"#,
        r#"the row says 'the "web" app stopped just now'"#,
        // An apostrophe after a quote, a `>` or a `)`, or before a figure, opens no text and hides none.
        r#""web"'s row says "the server's app stopped just now""#,
        r#""web"'s row says 'just now'"#,
        "<app>'s row says 'just now'",
        "the app (acme)'s row says 'just now'",
        r#"the '90s row says "the app's stopped just now""#,
        "the '90s row says 'just now'",
        "the row says how long ago ('just now')",
    ] {
        for word in ["Then", "Then it stops\n    And", "Then it stops\n    But", "Then it stops\n    *"] {
            assert_eq!(steps(DASHBOARD, &feature(&format!("    {word} {step}"))), [step], "{word}");
        }
    }
}

#[test]
fn refuses_such_words_in_the_examples_and_in_a_background() {
    let outline = "Feature: F\n  Scenario Outline: S\n    Then the row says \"called <when>\"\n\n    Examples:\n      | when |\n      | just now |\n      | 3 hours ago |\n      | 9 seconds ago |\n";
    assert_eq!(
        steps(DASHBOARD, outline),
        [r#"the row says "called 9 seconds ago""#, r#"the row says "called just now""#]
    );
    let shared = "Feature: F\n  Background:\n    Then it says \"just now\"\n\n  Scenario: S\n    Then a\n\n  Scenario: T\n    Then b\n";
    assert_eq!(steps(DASHBOARD, shared), [r#"it says "just now""#]);
}

#[test]
fn accepts_words_that_last_and_words_no_one_waits_for() {
    // The first as `projects.feature` has it now.
    for line in [
        r#"    Then the project "off-shop" says "Stopped · by the operator's token", and how long ago"#,
        r#"    Then the row says "4 minutes ago""#,
        r#"    Then the row says "3 hours ago""#,
        r#"    Then the row says "it took 5 seconds, a day ago""#,
        r#"    Then "shop" has just now stopped, as "web" did 5 seconds ago"#,
        r#"    And I type "just now""#,
        "    Then the operator's row has just now stopped, as the server's did",
        "    Then the servers' row has just now stopped, as the apps' did",
        r#"    Then the row "the operator's" has just now stopped, as "the server's" did"#,
        r#"    Then "web"'s row has just now stopped, as the server's did"#,
        "    Then the '90s row has just now stopped, as the server's did",
        "    Then the row says '4 minutes ago'",
        "    Given a row\n    And I type 'just now'",
        "    Given a row that says \"just now\"\n    And one that says \"5 seconds ago\"",
        "    # Then the row says \"just now\"",
        "    Then it prints:\n      \"\"\"\n      Then it says \"just now\"\n      \"\"\"",
    ] {
        assert!(steps(DASHBOARD, &feature(line)).is_empty(), "{line}");
    }
}

#[test]
fn accepts_such_words_where_the_clock_is_the_tests_own() {
    for said in [r#""just now""#, "'just now'"] {
        let text = feature(&format!("    Then the command says {said}"));
        for file in [
            "specs/features/builds.feature",
            "specs/features/site/tools.feature",
            "specs/features/dashboard.feature",
        ] {
            assert!(steps(file, &text).is_empty(), "{file}: {said}");
        }
    }
}

#[test]
fn says_why_such_words_fail_and_what_to_do() {
    let said = problems(DASHBOARD, &feature(r#"    Then the row says "just now""#)).join("\n");
    for part in [
        "specs/features/dashboard/projects.feature: the step `the row says \"just now\"`",
        "over within five seconds and do not come back",
        "in whichever words it has",
        "`saysHowLongAgo`",
        "a unit test with a fixed `now`",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}
