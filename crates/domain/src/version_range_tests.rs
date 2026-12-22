use proptest::prelude::*;

use super::*;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn allows(range: &str, version: &str) -> bool {
    Range::parse(range).unwrap().matches(&v(version))
}

#[test]
fn reads_a_version_with_or_without_its_v_and_nothing_more() {
    assert_eq!(Version::parse("v22.11.0"), Some(Version::new(22, 11, 0)));
    assert_eq!(Version::parse(" 9.15.0\n"), Some(Version::new(9, 15, 0)));
    for not in ["22", "22.11", "22.11.0.1", "22.x.0", "a.b.c", "22.11.0-rc.1", "", "-1.0.0"] {
        assert_eq!(Version::parse(not), None, "{not}");
    }
    assert_eq!(Version::new(22, 11, 0).to_string(), "22.11.0");
}

#[test]
fn orders_versions_by_number_not_by_text() {
    assert!(v("22.9.0") < v("22.11.0"));
    assert!(v("9.15.0") < v("10.0.0"));
}

#[test]
fn a_major_version_alone_is_every_release_of_it() {
    assert!(allows("20", "20.0.0"));
    assert!(allows("20", "20.18.1"));
    assert!(!allows("20", "21.0.0"));
    assert!(!allows("20", "19.9.9"));
    assert!(allows("20.x", "20.18.1"));
    assert!(allows("v20", "20.18.1"));
}

#[test]
fn a_minor_version_alone_is_its_patches() {
    assert!(allows("20.11", "20.11.7"));
    assert!(!allows("20.11", "20.12.0"));
    assert!(allows("20.11.x", "20.11.0"));
}

#[test]
fn a_whole_version_is_itself_alone() {
    assert!(allows("20.11.1", "20.11.1"));
    assert!(!allows("20.11.1", "20.11.2"));
    assert!(allows("=20.11.1", "20.11.1"));
}

#[test]
fn caret_keeps_the_first_part_that_is_not_zero() {
    assert!(allows("^20.11.1", "20.18.0"));
    assert!(!allows("^20.11.1", "20.11.0"));
    assert!(!allows("^20.11.1", "21.0.0"));
    assert!(allows("^0.2.3", "0.2.9"));
    assert!(!allows("^0.2.3", "0.3.0"));
    assert!(allows("^0.0.3", "0.0.3"));
    assert!(!allows("^0.0.3", "0.0.4"));
    assert!(allows("^20", "20.99.0"));
    assert!(allows("^0.x", "0.9.0"));
    assert!(!allows("^0.x", "1.0.0"));
}

#[test]
fn tilde_keeps_the_minor_version_when_it_names_one() {
    assert!(allows("~20.11.1", "20.11.9"));
    assert!(!allows("~20.11.1", "20.12.0"));
    assert!(allows("~20", "20.18.1"));
    assert!(!allows("~20", "21.0.0"));
}

#[test]
fn comparators_bound_from_either_side_and_join_by_spaces() {
    assert!(allows(">=18", "23.3.0"));
    assert!(!allows(">=18", "17.9.0"));
    assert!(allows(">=18 <23", "22.11.0"));
    assert!(!allows(">=18 <23", "23.0.0"));
    assert!(allows(">= 18.17.0", "18.17.0"));
    assert!(allows(">20", "21.0.0"));
    assert!(!allows(">20", "20.18.1"));
    assert!(allows(">20.1.0", "20.1.1"));
    assert!(allows("<=20", "20.18.1"));
    assert!(!allows("<=20", "21.0.0"));
    assert!(!allows("<20", "20.0.0"));
}

#[test]
fn alternatives_allow_any_one_of_them() {
    assert!(allows("18 || 20", "20.1.0"));
    assert!(allows("18 || 20", "18.0.0"));
    assert!(!allows("18 || 20", "19.0.0"));
    assert!(allows("^18.17 || >=20.3", "22.11.0"));
}

#[test]
fn a_hyphen_range_includes_both_ends() {
    assert!(allows("18.0.0 - 20", "20.18.1"));
    assert!(!allows("18.0.0 - 20", "21.0.0"));
    assert!(allows("18 - 20.11.1", "20.11.1"));
    assert!(!allows("18 - 20.11.1", "20.11.2"));
}

#[test]
fn a_star_or_nothing_is_any_version() {
    for any in ["*", "x", "", ">=0.0.0"] {
        assert!(allows(any, "22.11.0"), "{any:?}");
    }
    assert!(!allows("<*", "22.11.0"));
}

#[test]
fn refuses_what_npm_would_not_read_and_says_what() {
    let refused = Range::parse("lts/iron").unwrap_err();
    assert_eq!(refused.text, "lts/iron");
    assert!(refused.to_string().contains("is not a version range npm reads"), "{refused}");
    assert!(Range::parse("1.2.3.4").is_err());
    assert!(Range::parse(">=eighteen").is_err());
}

#[test]
fn says_the_one_version_a_range_allows_when_it_allows_one() {
    assert_eq!(Range::exactly(v("20.18.1")).only(), Some(v("20.18.1")));
    assert_eq!(Range::parse("=20.18.1").unwrap().only(), Some(v("20.18.1")));
    for many in ["20", "20.18", "^20.18.1", ">=20.18.1", "20.18.1 || 20.18.2", "*"] {
        assert_eq!(Range::parse(many).unwrap().only(), None, "{many}");
    }
}

#[test]
fn keeps_what_was_written() {
    assert_eq!(Range::parse(" >=18 <23 ").unwrap().as_str(), ">=18 <23");
}

#[test]
fn serializes_a_version_as_its_three_numbers() {
    let json = serde_json::to_string(&Version::new(22, 11, 0)).unwrap();
    assert_eq!(json, "\"22.11.0\"");
    assert_eq!(serde_json::from_str::<Version>(&json).unwrap(), Version::new(22, 11, 0));
    assert!(serde_json::from_str::<Version>("\"22\"").is_err());
}

fn version() -> impl Strategy<Value = Version> {
    (0u64..40, 0u64..40, 0u64..40).prop_map(|(a, b, c)| Version::new(a, b, c))
}

#[test]
fn says_whether_a_range_allows_any_release_of_a_major_as_npms_intersects_does() {
    let allows = |text: &str, major: u64| Range::parse(text).unwrap().allows_major(major);
    for text in
        ["1.x", "1", "1.4.x", "^1.2", "~1.1.0", ">=1", ">=0.9 <1.0.1", "*", "", "0.5 || 1.3.4", "1.0.0 - 2"]
    {
        assert!(allows(text, 1), "{text} allows a Bun 1");
    }
    for text in ["2.x", "<1", ">=1.2.3 <1.2.3", "^0.8", ">=2 || <0.5", ">1.2 <1.2.1"] {
        assert!(!allows(text, 1), "{text} allows no Bun 1");
    }
    assert!(!allows(">1.2 <1.3", 1), "past every 1.2 and below 1.3: nothing");
    assert!(allows(">1.2.0 <1.2.2", 1), "1.2.1, just past a bound");
}

proptest! {
    #[test]
    fn allowing_a_major_agrees_with_trying_its_releases(
        low in version(), high in version(), op in 0usize..4, major in 0u64..6,
    ) {
        let ops = [">=", ">", "<", "<="];
        let ops2 = ["<", "<=", ">=", ">"];
        let text = format!("{}{low} {}{high}", ops.get(op).unwrap(), ops2.get(op).unwrap());
        let range = Range::parse(&text).unwrap();
        let tried = (0..8).flat_map(|minor| (0..8).map(move |patch| Version::new(major, minor, patch)));
        let found = tried.into_iter().any(|version| range.matches(&version));
        if found {
            prop_assert!(range.allows_major(major), "{}", text);
        }
    }
}

proptest! {
    #[test]
    fn a_version_reads_back_from_how_it_is_written(version in version()) {
        prop_assert_eq!(Version::parse(&version.to_string()), Some(version));
    }

    #[test]
    fn exactly_allows_the_version_and_no_other(version in version(), other in version()) {
        prop_assert!(Range::exactly(version).matches(&version));
        prop_assert_eq!(Range::exactly(version).matches(&other), version == other);
    }

    #[test]
    fn a_caret_or_a_tilde_range_allows_its_own_version(version in version()) {
        for op in ["^", "~", ">=", "<=", ""] {
            let range = Range::parse(&format!("{op}{version}")).unwrap();
            prop_assert!(range.matches(&version), "{}{}", op, version);
        }
    }

    #[test]
    fn a_major_version_alone_allows_exactly_its_releases(major in 0u64..40, version in version()) {
        prop_assert_eq!(Range::parse(&major.to_string()).unwrap().matches(&version), version.major == major);
    }

    #[test]
    fn never_panics_on_any_text(text in ".{0,40}") {
        let _ = Range::parse(&text);
    }
}

#[test]
fn reads_a_range_of_numbers_as_large_as_a_repository_can_write_and_matches_no_release_by_it() {
    let most = u64::MAX;
    for range in ["^{}.0.0", "~{}", "{}", "<={}.1 >={}", "~1.{}", "^0.0.{}", "^0.{}.0", ">{}"] {
        let range = range.replace("{}", &most.to_string());
        assert!(!allows(&range, "22.11.0"), "{range}");
    }
    assert!(allows(&format!("<={most}"), "22.11.0"));
}
