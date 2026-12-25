//! Holds the count of a route's work to what the compiler does: what is repeated, looked behind for or read in any case.

use super::{ANY_CASE, LETTERS, pattern_work, route_work};
use crate::{Conditions, RouteCondition};

const WIDE: &str = "[\\^A-\u{10ffff}]";

fn given(value: &str) -> Conditions {
    let condition =
        RouteCondition { field: "host".to_owned(), key: None, value: Some(value.to_owned()), tests: vec![] };
    Conditions { has: vec![condition], missing: vec![] }
}

#[test]
fn counts_one_inside_another_multiply_and_side_by_side_add() {
    let letter = pattern_work("\\w");
    assert!(letter > LETTERS);
    assert!(pattern_work("\\w{100}") > 100 * LETTERS);
    assert!(pattern_work("(?:\\w{99}){99}") > 99 * 99 * LETTERS);
    assert!(pattern_work("\\w{0,100}") > 100 * LETTERS, "the most it may repeat");
    assert!(pattern_work("\\w{9}-\\w{9}-\\w{9}") < 30 * letter);
}

#[test]
fn a_number_in_a_class_counts_nothing() {
    assert!(pattern_work("[0-9]{4}-[0-9]{2}-[0-9]{2}") < 500);
    assert_eq!(pattern_work("[2-9]{4}"), pattern_work("[0-1]{4}"));
}

#[test]
fn a_wide_class_in_any_case_is_dear_however_it_is_asked_for() {
    for pattern in [format!("(?i){WIDE}"), format!("(?i:{WIDE})"), "(?i)\\W".to_owned()] {
        assert!(pattern_work(&pattern) > ANY_CASE, "{pattern}");
    }
    assert!(pattern_work(WIDE) < 1_000);
    assert!(pattern_work("(?i)[a-z0-9]") < 1_000, "a small one is looked up at once");
}

#[test]
fn look_behinds_in_one_another_and_references_multiply() {
    let nested = |depth: usize| format!("{}a{}", "(?<=".repeat(depth), "+)b".repeat(depth));
    assert!(pattern_work(&nested(8)) > 50 * pattern_work(&nested(4)));
    assert_eq!(pattern_work(&nested(60)), usize::MAX);
    assert!(pattern_work("(\\w{9})\\1\\1") > 4 * pattern_work("(\\w{9})"));
}

#[test]
fn counts_every_condition_as_it_is_compiled() {
    let when = given("\\w{100}");
    let one = route_work("/a", &when) - route_work("/a", &Conditions::default());
    let both = Conditions { has: when.has.clone(), missing: when.has };
    assert_eq!(route_work("/a", &both), route_work("/a", &Conditions::default()) + 2 * one);
    assert!(
        route_work("/a", &given("a)\\w{100}(?:b")) > 100 * LETTERS,
        "a value that closes the group it is put in"
    );
}

#[test]
fn counts_a_source_that_repeats_and_never_wraps_round() {
    let none = Conditions::default();
    assert!(route_work("/:a(\\w{9})*", &none) > route_work("/:a(\\w{9})", &none) + 9 * LETTERS);
    assert_eq!(pattern_work("(?:(?:(?:a{65000}){65000}){65000}){65000}\\w{65000}"), usize::MAX);
    assert_eq!(pattern_work("("), 1, "one that cannot be read is not compiled");
}
