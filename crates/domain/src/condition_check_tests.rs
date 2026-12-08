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

fn bound(pairs: &[(&str, &str)]) -> Judged {
    Judged::Holds(pairs.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect())
}

#[test]
fn a_key_given_no_value_binds_the_value_it_holds_under_its_name() {
    let session =
        Check::compile(ConditionField::Cookie, Some("session".to_owned()), Vec::new(), None).unwrap();
    assert_eq!(session.judge(values(&["abc"])), bound(&[("session", "abc")]));
    // A name a destination could not say binds nothing, nor does a key whose value is given as tests.
    let dashed = check(ConditionField::Header, Vec::new(), None);
    assert_eq!(dashed.judge(values(&["admin"])), bound(&[]));
    let tested = Check::compile(
        ConditionField::Cookie,
        Some("session".to_owned()),
        vec![KeyTest::Prefix("a".to_owned())],
        None,
    )
    .unwrap();
    assert_eq!(tested.judge(values(&["abc"])), bound(&[]));
}

#[test]
fn a_host_matched_by_a_pattern_binds_the_host_and_a_named_group_of_its_name_wins() {
    let host = |pattern: &str| Check::compile(ConditionField::Host, None, Vec::new(), Some(pattern)).unwrap();
    assert_eq!(
        host(r"[a-z]+\.example\.com").judge(values(&["shop.example.com"])),
        bound(&[("host", "shop.example.com")])
    );
    assert_eq!(
        host(r"(?<host>[a-z]+)\.example\.com").judge(values(&["shop.example.com"])),
        bound(&[("host", "shop")])
    );
    // A host given only tests binds nothing.
    let tested =
        Check::compile(ConditionField::Host, None, vec![KeyTest::Suffix(".com".to_owned())], None).unwrap();
    assert_eq!(tested.judge(values(&["shop.example.com"])), bound(&[]));
}

#[test]
fn a_query_parameters_value_is_bound_escaped_so_it_cannot_end_the_part_it_is_filled_into() {
    let next = Check::compile(ConditionField::Query, Some("next".to_owned()), Vec::new(), None).unwrap();
    assert_eq!(next.judge(values(&["/a?b=1&c\r\n"])), bound(&[("next", "%2Fa%3Fb%3D1%26c%0D%0A")]));
    let group =
        Check::compile(ConditionField::Query, Some("q".to_owned()), Vec::new(), Some("(?<term>.+)")).unwrap();
    assert_eq!(group.judge(values(&["a b"])), bound(&[("term", "a%20b")]));
}
