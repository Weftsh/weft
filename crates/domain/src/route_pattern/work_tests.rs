//! Holds the count of a route's work to what the compiler does: what is repeated, looked behind for or read in any case.

use fancy_regex::Expr;

use super::{EVERY_CHARACTER, LETTERS, PUT_TOGETHER, class_work, pattern_work, route_work};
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
        assert!(pattern_work(&pattern) > EVERY_CHARACTER, "{pattern}");
    }
    assert!(pattern_work(WIDE) < 1_000);
    assert!(pattern_work("(?i)[a-z0-9]") < 1_000, "a small one is looked up at once");
    assert!(pattern_work("(?i)[\\w.-]") < EVERY_CHARACTER, "letters are far from every character");
}

/// Each reads the whole set again in any case, and 64 KB of `\p{Any}` took 70 s (25 December 2026).
#[test]
fn whatever_may_look_a_wide_class_up_again_is_counted_each_time() {
    let again =
        ["\\p{Any}", "\\P{L}", "\\pL", "\\p{Any}a", "\\D", "[^a]", "[:^alpha:]", "--a", "&&\\w", "~~[a]"];
    for item in again {
        let pattern = format!("(?i)[!-\u{10ffff}{}]", item.repeat(1_000));
        assert!(Expr::parse_tree(&pattern).is_ok(), "{item}");
        assert!(pattern_work(&pattern) > 1_000 * EVERY_CHARACTER, "{item}");
    }
}

/// 2 KB of it took 25 ms as it is written, three times what was counted.
#[test]
fn wide_sets_put_together_are_counted_each_time() {
    let together = |times: usize| format!("[{}]", "\\pL[^\\w]".repeat(times));
    assert!(pattern_work(&together(1_000)) > 1_000 * 3 * PUT_TOGETHER);
}

/// What a letter after `\` means is the compiler's to say: one not known to be small counts as every character.
#[test]
fn an_escape_nobody_named_is_dear() {
    let small = "dstnrfvw";
    for letter in ('A'..='Z').chain('a'..='z').filter(|letter| !small.contains(*letter)) {
        assert!(class_work(&format!("[\\{letter}]"), true) > EVERY_CHARACTER, "\\{letter}");
    }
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
