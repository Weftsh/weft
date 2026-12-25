use crate::{
    BuildOutput, ConditionField, ConditionValue, KeyTest, OutputCondition, OutputOutcome, OutputResolution,
    OutputRoute, OutputRoutes, OutputStep, RouteEntry, Seen, Transform, TransformKey, TransformOp,
    TransformScope,
};

fn condition(field: ConditionField, key: Option<&str>, value: Option<ConditionValue>) -> OutputCondition {
    OutputCondition { field, key: key.map(str::to_owned), value }
}

fn header(key: &str) -> OutputCondition {
    condition(ConditionField::Header, Some(key), None)
}

fn pattern(text: &str) -> Option<ConditionValue> {
    Some(ConditionValue::Pattern(text.to_owned()))
}

fn entry(src: &str, dest: &str) -> RouteEntry {
    RouteEntry { src: src.to_owned(), dest: Some(dest.to_owned()), ..RouteEntry::default() }
}

fn compiled(entries: Vec<RouteEntry>, functions: &[&str]) -> (OutputRoutes, Vec<String>) {
    let routes = entries.into_iter().map(OutputRoute::Route).collect();
    let functions = functions.iter().map(|f| (*f).to_owned()).collect();
    BuildOutput { routes, functions, ..BuildOutput::default() }.compile()
}

fn walk(routes: &OutputRoutes, path: &str, headers: &[(&str, &str)]) -> OutputResolution {
    let headers = headers.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect();
    let seen = Seen { host: "acme.example.com".to_owned(), headers };
    match routes.begin_seen("GET", path, seen, |_| false) {
        OutputStep::Done(resolution) => resolution,
        OutputStep::Middleware { .. } => panic!("no middleware here"),
    }
}

fn function(name: &str) -> OutputOutcome {
    OutputOutcome::Function(name.to_owned())
}

#[test]
fn a_route_matches_only_a_request_that_holds_what_it_must_have_and_lacks_what_it_must_not() {
    // As Next.js's routes send a request with its `rsc` header to the page's flight data.
    let rsc = RouteEntry { has: vec![header("rsc")], ..entry("^/(.*)$", "/flight") };
    let guest = RouteEntry {
        missing: vec![condition(ConditionField::Cookie, Some("session"), None)],
        ..entry("^/(.*)$", "/guest")
    };
    let (routes, skipped) =
        compiled(vec![rsc, guest, entry("^/(.*)$", "/page")], &["flight", "guest", "page"]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(walk(&routes, "/about", &[("rsc", "1")]).outcome, function("flight"));
    assert_eq!(walk(&routes, "/about", &[]).outcome, function("guest"));
    assert_eq!(walk(&routes, "/about", &[("cookie", "session=abc")]).outcome, function("page"));
    // With nothing seen, as `begin` walks: no header, no cookie.
    assert_eq!(routes.resolve("GET", "/about", |_| false).outcome, function("guest"));
}

#[test]
fn a_value_must_match_whole_and_its_named_groups_fill_the_route() {
    let site = RouteEntry {
        has: vec![condition(ConditionField::Host, None, pattern(r"(?<site>[a-z]+)\.example\.com"))],
        headers: vec![("x-site".to_owned(), "$site".to_owned())],
        ..entry("^/(.*)$", "/sites/$site/$1")
    };
    let (routes, _) = compiled(vec![site, entry("^/(.*)$", "/fallback")], &["sites/acme/docs", "fallback"]);
    let resolution = walk(&routes, "/docs", &[]);
    assert_eq!(resolution.outcome, function("sites/acme/docs"));
    assert_eq!(resolution.headers, [("x-site".to_owned(), "acme".to_owned())]);
    // A value the pattern matches only in part does not hold.
    let partial = RouteEntry {
        has: vec![condition(ConditionField::Header, Some("x-v"), pattern("1"))],
        ..entry(".*", "/one")
    };
    let (routes, _) = compiled(vec![partial, entry(".*", "/other")], &["one", "other"]);
    assert_eq!(walk(&routes, "/", &[("x-v", "1")]).outcome, function("one"));
    assert_eq!(walk(&routes, "/", &[("x-v", "12")]).outcome, function("other"));
}

#[test]
fn what_a_visitors_value_brings_in_is_never_filled_again() {
    let tag = RouteEntry {
        has: vec![condition(ConditionField::Header, Some("x-tag"), pattern("(?<tag>.*)"))],
        headers: vec![("x-said".to_owned(), "$tag after $1".to_owned())],
        continue_after: true,
        ..RouteEntry { src: "^/(secret)$".to_owned(), ..RouteEntry::default() }
    };
    let (routes, _) = compiled(vec![tag], &[]);
    let said = walk(&routes, "/secret", &[("x-tag", "$1 and $tag")]).headers;
    assert_eq!(said, [("x-said".to_owned(), "$1 and $tag after secret".to_owned())]);
}

#[test]
fn a_key_given_no_value_and_a_hosts_pattern_bind_what_the_request_holds() {
    let bound = RouteEntry {
        has: vec![
            condition(ConditionField::Host, None, pattern(r"[a-z]+\.example\.com")),
            condition(ConditionField::Cookie, Some("session"), None),
            condition(ConditionField::Query, Some("next"), None),
        ],
        headers: vec![("x-bound".to_owned(), "$host $session $next".to_owned())],
        ..entry("^/(.*)$", "/page")
    };
    let (routes, _) = compiled(vec![bound], &["page"]);
    let headers = walk(&routes, "/a?next=/b%26c", &[("cookie", "session=s1")]).headers;
    assert_eq!(headers, [("x-bound".to_owned(), "acme.example.com s1 %2Fb%26c".to_owned())]);
}

#[test]
fn every_test_of_a_value_must_pass() {
    let tests = vec![KeyTest::Prefix("v".to_owned()), KeyTest::NotIn(vec!["v0".to_owned()])];
    let value = Some(ConditionValue::Where { tests, pattern: Some("v(?<major>[0-9]+)".to_owned()) });
    let versioned = RouteEntry {
        has: vec![condition(ConditionField::Query, Some("api"), value)],
        ..entry("^/api$", "/api-$major")
    };
    let (routes, _) = compiled(vec![versioned, entry("^/api$", "/api-none")], &["api-2", "api-none"]);
    assert_eq!(walk(&routes, "/api?api=v2", &[]).outcome, function("api-2"));
    assert_eq!(walk(&routes, "/api?api=v0", &[]).outcome, function("api-none"));
    assert_eq!(walk(&routes, "/api?api=2", &[]).outcome, function("api-none"));
}

fn transform(scope: TransformScope, op: TransformOp, key: &str, args: &[&str]) -> Transform {
    let args = args.iter().map(|a| (*a).to_owned()).collect();
    Transform {
        env: Vec::new(),
        scope,
        op,
        key: Some(TransformKey::Named(key.to_owned())),
        args,
        fallback: false,
    }
}

#[test]
fn a_condition_reads_the_request_as_the_routes_before_it_left_it() {
    let first = RouteEntry {
        src: ".*".to_owned(),
        continue_after: true,
        transforms: vec![
            transform(TransformScope::RequestQuery, TransformOp::Delete, "__pathname", &[]),
            transform(TransformScope::RequestHeaders, TransformOp::Set, "x-kit", &["isr"]),
        ],
        ..RouteEntry::default()
    };
    let pathname = RouteEntry {
        has: vec![condition(ConditionField::Query, Some("__pathname"), None)],
        ..entry(".*", "/forged")
    };
    let kit = RouteEntry {
        has: vec![condition(ConditionField::Header, Some("x-kit"), pattern("isr"))],
        ..entry(".*", "/kit")
    };
    let (routes, _) = compiled(vec![first, pathname, kit], &["forged", "kit"]);
    let resolution = walk(&routes, "/blog?__pathname=/x", &[("x-kit", "from-the-visitor")]);
    assert_eq!(resolution.outcome, function("kit"));
}

#[test]
fn a_condition_the_router_cannot_read_leaves_its_route_out_but_never_its_middleware() {
    let broken = || vec![condition(ConditionField::Header, Some("x-a"), pattern("(?<open"))];
    let route = RouteEntry { has: broken(), ..entry(".*", "/never") };
    let middleware = RouteEntry {
        src: ".*".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        has: broken(),
        ..RouteEntry::default()
    };
    let (routes, skipped) = compiled(vec![route, entry(".*", "/page")], &["never", "page"]);
    assert_eq!(walk(&routes, "/", &[("x-a", "1")]).outcome, function("page"));
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(skipped[0].starts_with("`(?<open` of a condition of `.*` ("), "{skipped:?}");
    assert!(!skipped[0].contains("position"), "a position counts the router's anchoring: {skipped:?}");
    let (routes, skipped) = compiled(vec![middleware], &["_middleware"]);
    assert!(skipped[0].ends_with("so its middleware runs without it"), "{skipped:?}");
    let step = routes.begin_seen("GET", "/", Seen::default(), |_| false);
    assert!(matches!(step, OutputStep::Middleware { .. }), "{step:?}");
}

#[test]
fn a_middleware_route_runs_only_where_its_conditions_hold_and_reads_what_it_left() {
    let middleware = RouteEntry {
        src: ".*".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        missing: vec![header("x-prefetch")],
        ..RouteEntry::default()
    };
    let signed = RouteEntry { has: vec![header("x-signed")], ..entry(".*", "/signed") };
    let (routes, _) =
        compiled(vec![middleware, signed, entry(".*", "/page")], &["_middleware", "signed", "page"]);
    assert_eq!(walk(&routes, "/", &[("x-prefetch", "1")]).outcome, function("page"));
    let step = routes.begin_seen("GET", "/", Seen::default(), |_| false);
    let OutputStep::Middleware { mut walk, .. } = step else { panic!("the middleware runs first") };
    walk.seen_again(vec![("x-signed".to_owned(), "yes".to_owned())]);
    let OutputStep::Done(resolution) = routes.resume(walk, "GET", None, |_| false) else { panic!("done") };
    assert_eq!(resolution.outcome, function("signed"));
}

/// The processor time this thread has had, in hundredths of a second, as in `log_line_work_tests.rs`. Linux alone says it.
#[cfg(target_os = "linux")]
fn worked() -> u64 {
    let stat = std::fs::read_to_string("/proc/thread-self/stat").expect("Linux says what a thread has had");
    // The thread's name comes first, in brackets, and may hold a space. `utime` and `stime` are the 12th and 13th after it.
    let (_, after) = stat.rsplit_once(") ").expect("a name in brackets");
    after.split(' ').skip(11).take(2).map(|ticks| ticks.parse::<u64>().expect("a number")).sum()
}

#[test]
fn a_pattern_that_calls_itself_or_asks_a_condition_is_left_out_and_named() {
    // The fuzz target's source: it recursed into itself, past ten seconds on one path (decision 0117).
    let calls_itself = concat!(
        "^/P~~~~~~~~~~~~z~~|~~~=~~~~~?~~~~~|sourcespi?(?P>0)~~~~~~~v~~~~~~(?>pia?.)~~~~~~~v~~~~~~~~~~~~z~~|~~~=~~~~~?",
        "~~~~~|sourcespi?(?P>0)~~~~~~~v~~~~~~~~%0e%="
    );
    let mut asks = entry(".*", "/never");
    asks.has = vec![condition(ConditionField::Header, Some("x-a"), pattern("(a)?(?(1)b|c)"))];
    let routes = vec![entry(calls_itself, "/never"), asks, entry(".*", "/page")];
    let (routes, skipped) = compiled(routes, &["never", "page"]);
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert!(skipped[0].contains("(it uses a subroutine call, which JavaScript's"), "{skipped:?}");
    assert!(skipped[1].contains("(it uses a conditional, which JavaScript's"), "{skipped:?}");
    #[cfg(target_os = "linux")]
    let start = worked();
    for path in ["/", "/Psourcespi", "/sourcespisourcespi", "/%2e%2e/etc"] {
        assert_eq!(walk(&routes, path, &[("x-a", "ab")]).outcome, function("page"), "{path}");
    }
    // A second of work, less the two hundredths that `worked` may cut off.
    #[cfg(target_os = "linux")]
    {
        let hundredths = worked() - start;
        assert!(hundredths < 98, "{hundredths} hundredths of a second of work");
    }
}
