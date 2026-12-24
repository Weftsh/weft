use super::timed;

/// The step lines `lines`, in a scenario of a feature file, that are refused.
fn refused(lines: &str) -> Vec<String> {
    let text = format!("Feature: F\n\n  Scenario: S\n    Given a server\n    When it connects\n{lines}\n");
    timed(&text).into_iter().collect()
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
    assert_eq!(Vec::from_iter(timed(outline)), ["within 5 seconds it stops"]);
    let step = "    And within 5 seconds it runs\n";
    let shared = format!(
        "Feature: F\n  Background:\n    Given a server\n{step}\n  Scenario: S\n    Then a\n\n  Scenario: T\n    Then b\n"
    );
    assert_eq!(Vec::from_iter(timed(&shared)), ["within 5 seconds it runs"]);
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
