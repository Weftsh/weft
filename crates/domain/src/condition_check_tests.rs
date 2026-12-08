use super::*;

/// A pattern whose look-ahead keeps it in fancy-regex's own backtracking engine, which on a long run of `a`s with no
/// `b` after them gives up past its limit rather than answer.
pub(crate) const BACKTRACKS: &str = r"(?:a|a)*(?!q)b";

pub(crate) fn backtracks_on() -> String {
    format!("{}c", "a".repeat(25))
}

fn check(field: ConditionField, tests: Vec<KeyTest>, pattern: Option<&str>) -> Check {
    Check::compile(field, Some("x-role".to_owned()), tests, pattern).unwrap()
}

fn values(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_owned()).collect()
}

#[test]
fn holds_for_a_value_that_passes_every_test_and_matches_the_pattern_whole() {
    let admin = check(ConditionField::Header, vec![KeyTest::Eq("admin".to_owned())], None);
    assert_eq!(admin.judge(values(&["admin"])), Judged::Holds(Vec::new()));
    assert_eq!(admin.judge(values(&["guest"])), Judged::Not);
    assert_eq!(admin.judge(values(&[])), Judged::Not);
    // Of a key held more than once, any value will do.
    assert_eq!(admin.judge(values(&["guest", "admin"])), Judged::Holds(Vec::new()));
    let both = check(ConditionField::Header, vec![KeyTest::Prefix("v".to_owned())], Some(r"v(?<major>\d+)"));
    assert_eq!(both.judge(values(&["v12"])), Judged::Holds(vec![("major".to_owned(), "12".to_owned())]));
    assert_eq!(both.judge(values(&["v12-beta"])), Judged::Not);
    assert_eq!(both.judge(values(&["12"])), Judged::Not);
}

#[test]
fn a_host_is_tested_in_any_case() {
    let host = check(ConditionField::Host, vec![KeyTest::Eq("Shop.Example.com".to_owned())], None);
    assert_eq!(host.judge(values(&["shop.example.com"])), Judged::Holds(Vec::new()));
}

#[test]
fn a_value_the_pattern_cannot_judge_in_time_is_neither_a_match_nor_a_miss() {
    let slow = check(ConditionField::Header, Vec::new(), Some(BACKTRACKS));
    assert_eq!(slow.judge(vec![backtracks_on()]), Judged::Unsure);
    // Another value that matches still makes it hold.
    assert_eq!(slow.judge(vec![backtracks_on(), "aab".to_owned()]), Judged::Holds(Vec::new()));
}

#[test]
fn says_why_a_pattern_cannot_be_read_without_the_position_the_anchoring_moves() {
    let Err((pattern, why)) = Check::compile(ConditionField::Header, None, Vec::new(), Some("(unclosed"))
    else {
        panic!("an unclosed group is not a pattern");
    };
    assert_eq!(pattern, "(unclosed");
    assert!(!why.contains("position"), "{why}");
}
