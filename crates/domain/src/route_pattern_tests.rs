use proptest::prelude::*;

use super::*;

fn matches(source: &str, path: &str) -> Option<Captures> {
    PathPattern::parse(source).unwrap().captures(&CanonicalPath::of(path))
}

fn named(source: &str, path: &str, name: &str) -> Option<String> {
    matches(source, path).and_then(|c| c.named.get(name).cloned())
}

#[test]
fn matches_literal_paths_exactly_and_case_sensitively() {
    assert!(matches("/about", "/about").is_some());
    assert!(matches("/about", "/About").is_none());
    assert!(matches("/about", "/about/").is_none(), "strict: a trailing slash is a different path");
    assert!(matches("/a.b", "/axb").is_none(), "a dot is literal");
}

#[test]
fn captures_one_segment_per_named_parameter() {
    assert_eq!(named("/blog/:slug", "/blog/hello-world", "slug").as_deref(), Some("hello-world"));
    assert!(matches("/blog/:slug", "/blog/a/b").is_none());
    assert!(matches("/blog/:slug", "/blog/").is_none());
}

#[test]
fn handles_optional_and_repeated_parameters() {
    assert_eq!(named("/user/:id?", "/user", "id").as_deref(), Some(""));
    assert_eq!(named("/user/:id?", "/user/7", "id").as_deref(), Some("7"));
    assert_eq!(named("/docs/:path*", "/docs", "path").as_deref(), Some(""));
    assert_eq!(named("/docs/:path*", "/docs/a/b/c", "path").as_deref(), Some("a/b/c"));
    assert!(matches("/docs/:path+", "/docs").is_none());
    assert_eq!(named("/docs/:path+", "/docs/a/b", "path").as_deref(), Some("a/b"));
}

#[test]
fn honours_a_parameters_own_pattern_and_unnamed_groups() {
    assert_eq!(named("/post/:id(\\d+)", "/post/42", "id").as_deref(), Some("42"));
    assert!(matches("/post/:id(\\d+)", "/post/abc").is_none());
    let all = matches("/(.*)", "/any/thing").unwrap();
    assert_eq!(all.positional, ["any/thing"]);
    assert!(matches("/(.*)", "/").is_some());
}

#[test]
fn reads_a_negative_look_ahead_as_an_app_sends_everything_but_its_api_to_one_page() {
    let source = "/((?!api/).*)";
    assert_eq!(matches(source, "/about").map(|c| c.positional), Some(vec!["about".to_owned()]));
    assert!(matches(source, "/api/users").is_none());
    assert!(matches(source, "/apis").is_some(), "only `api/` is left out");
}

#[test]
fn refuses_what_it_does_not_support() {
    assert!(PathPattern::parse("/a{-:b}").is_err());
    assert!(PathPattern::parse("/a/(b").is_err());
    assert!(PathPattern::parse("/:id((x)y)").is_err(), "a capture inside a parameter would shift $n");
}

#[test]
fn fills_destinations_from_names_and_positions() {
    let captures = matches("/api/:path*", "/api/v1/users").unwrap();
    assert_eq!(fill("https://api.example.com/:path*", &captures), "https://api.example.com/v1/users");
    assert_eq!(fill("http://localhost:8080/:path", &captures), "http://localhost:8080/v1/users");
    let captures = matches("/old/(.*)", "/old/x/y").unwrap();
    assert_eq!(fill("/new/$1", &captures), "/new/x/y");
    assert_eq!(fill("/new/$2", &captures), "/new/", "a missing position is empty");
    assert_eq!(fill("/keep/:unknown", &captures), "/keep/:unknown");
}

#[test]
fn starts_a_destinations_query_at_the_question_mark_after_a_name_as_vercel_reads_a_url() {
    let captures = matches("/u/:id", "/u/7").unwrap();
    assert_eq!(fill("/api/users/:id?from=u", &captures), "/api/users/7?from=u");
    assert_eq!(fill("/api/users/:id?", &captures), "/api/users/7", "nothing after it: no query");
    assert_eq!(fill("/api?id=:id", &captures), "/api?id=7");
}

proptest! {
    /// A named segment captures exactly the segment it was given, and fills back to the same path.
    #[test]
    fn a_segment_round_trips_through_source_and_destination(segment in "[A-Za-z0-9._~-]{1,20}") {
        prop_assume!(segment != "." && segment != "..");
        let path = format!("/blog/{segment}");
        let captures = matches("/blog/:slug", &path).unwrap();
        prop_assert_eq!(captures.named.get("slug"), Some(&segment));
        prop_assert_eq!(fill("/blog/:slug", &captures), path);
    }

    /// Literal text never acts as a pattern, however many regex characters it holds.
    #[test]
    fn literal_text_is_never_a_pattern(text in "[a-z.+^$|\\[\\]]{1,12}") {
        let source = format!("/{text}");
        // `/.` and `/..` name no place of their own: no path a visitor sends is ever one.
        prop_assume!(!text.contains('(') && !text.contains(':') && text != "." && text != "..");
        let pattern = PathPattern::parse(&source).unwrap();
        let longer = format!("/{text}x");
        prop_assert!(pattern.captures(&CanonicalPath::of(&source)).is_some());
        prop_assert!(pattern.captures(&CanonicalPath::of(&longer)).is_none());
    }
}

#[test]
fn refuses_what_javascripts_regular_expressions_do_not_have() {
    // The first is the fuzz target's: a conditional on a group that does not exist, which panicked in the engine
    // as it matched (decision 0117). The rest are Oniguruma's and PCRE's, never JavaScript's.
    for source in [
        "/((?(5)LQp!\x16T)*/\x16l)",
        "/(a(?P>1)?)",
        "/(a\\g<1>?)",
        "/(a\\Kb)",
        "/(\\Ga)",
        "/(a(*FAIL)|b)",
        "/((?~abc))",
    ] {
        let error = PathPattern::parse(source).expect_err(source).to_string();
        assert!(error.contains("which JavaScript's regular expressions do not have"), "{source}: {error}");
    }
}

#[test]
fn keeps_look_around_and_atomic_groups() {
    assert!(matches("/((?!api/).*)", "/about").is_some());
    assert!(matches("/((?!api/).*)", "/api/users").is_none());
    assert!(matches("/:id((?<=/)\\d+)", "/42").is_some());
    assert!(matches("/:once((?:a|b)(?>c))", "/ac").is_some());
}
