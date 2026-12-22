//! What a vercel.json route's `has` conditions capture, filled into its destination and its headers (decision 0152).

use super::*;
use crate::ConfigKind;
use crate::deploy_spec::{HeaderRule, Redirect, Rewrite};

fn has(field: &str, key: Option<&str>, value: Option<&str>) -> RouteCondition {
    RouteCondition {
        field: field.into(),
        key: key.map(Into::into),
        value: value.map(Into::into),
        tests: vec![],
    }
}

fn when(has: Vec<RouteCondition>) -> Conditions {
    Conditions { has, missing: vec![] }
}

type Pairs<'a> = &'a [(&'a str, &'a str)];

/// What `table` does with `path`, on `host`, sent with `headers`, `cookies` and `query`.
fn sent(
    table: &RouteTable,
    path: &str,
    host: &str,
    (headers, cookies, query): (Pairs, Pairs, Pairs),
) -> Resolution {
    let owned = |pairs: Pairs| -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    };
    let (headers, cookies, query) = (owned(headers), owned(cookies), owned(query));
    let request = RouteRequest { path, host, headers: &headers, cookies: &cookies, query: &query };
    table.resolve(&request, |_| false)
}

fn rewrite(destination: &str) -> RouteOutcome {
    RouteOutcome::Rewrite { destination: destination.into() }
}

#[test]
fn a_key_given_no_value_fills_the_destination_by_its_name_over_a_segment_of_the_same_name() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = vec![
        Rewrite {
            env: Vec::new(),
            source: "/u/:id".into(),
            destination: "/users/:id?via=:session".into(),
            when: when(vec![has("query", Some("id"), None), has("cookie", Some("session"), None)]),
        },
        Rewrite {
            env: Vec::new(),
            source: "/u/:id".into(),
            destination: "/users/:id".into(),
            when: Conditions::default(),
        },
    ];
    let table = RouteTable::compile(&spec).unwrap();
    let none: Pairs = &[];
    let both = sent(&table, "/u/7", "shop.weft.test", (none, &[("session", "s1")], &[("id", "9")]));
    assert_eq!(both.outcome, rewrite("/users/9?via=s1"));
    assert_eq!(sent(&table, "/u/7", "shop.weft.test", (none, none, none)).outcome, rewrite("/users/7"));
}

#[test]
fn a_hosts_pattern_and_a_values_named_groups_fill_a_redirect() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.redirects = vec![Redirect {
        env: Vec::new(),
        source: "/docs/:page".into(),
        destination: "https://:site.example.com/:page?from=:host&v=:major".into(),
        status: 307,
        when: when(vec![
            has("host", None, Some(r"(?<site>[a-z]+)\.weft\.test")),
            has("header", Some("x-version"), Some(r"v(?<major>\d+)")),
        ]),
    }];
    let table = RouteTable::compile(&spec).unwrap();
    let none: Pairs = &[];
    let resolution = sent(&table, "/docs/intro", "shop.weft.test", (&[("x-version", "v3")], none, none));
    let location = "https://shop.example.com/intro?from=shop.weft.test&v=3".to_owned();
    assert_eq!(resolution.outcome, RouteOutcome::Redirect { location, status: 307 });
}

#[test]
fn a_header_rule_fills_its_names_and_values_only_once_something_is_captured() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    let rule = |source: &str, conditions: Vec<RouteCondition>, headers: &[(&str, &str)]| HeaderRule {
        source: source.into(),
        headers: headers.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        when: when(conditions),
    };
    spec.headers = vec![
        rule(
            "/(.*)",
            vec![has("cookie", Some("team"), None)],
            &[("x-team", ":team"), ("x-:team-seen", "yes")],
        ),
        rule("/(.*)", vec![], &[("x-price", "$1 at :team")]),
    ];
    let table = RouteTable::compile(&spec).unwrap();
    let none: Pairs = &[];
    let headers = sent(&table, "/a", "shop.weft.test", (none, &[("team", "acme")], none)).headers;
    let expected = [("x-team", "acme"), ("x-acme-seen", "yes"), ("x-price", "$1 at :team")];
    assert_eq!(headers, expected.map(|(k, v)| (k.to_owned(), v.to_owned())));
}

#[test]
fn what_a_visitors_value_brings_in_is_never_filled_again_and_a_query_value_comes_escaped() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.redirects = vec![Redirect {
        env: Vec::new(),
        source: "/go/:path(.*)".into(),
        destination: "/to/:path*?next=:next&user=:user".into(),
        status: 302,
        when: when(vec![has("query", Some("next"), None), has("header", Some("user"), None)]),
    }];
    let table = RouteTable::compile(&spec).unwrap();
    let none: Pairs = &[];
    let resolution =
        sent(&table, "/go/x", "shop.weft.test", (&[("user", ":path $1")], none, &[("next", "%0D%0Aa%26b")]));
    let location = "/to/x?next=%0D%0Aa%26b&user=:path $1".to_owned();
    assert_eq!(resolution.outcome, RouteOutcome::Redirect { location, status: 302 });
}

#[test]
fn a_later_conditions_value_of_a_name_replaces_an_earlier_ones() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    let tagged = |field: &str, key: &str| has(field, Some(key), Some("(?<tag>.+)"));
    spec.rewrites = vec![Rewrite {
        env: Vec::new(),
        source: "/(.*)".into(),
        destination: "/tags/:tag".into(),
        when: when(vec![tagged("header", "x-tag"), tagged("cookie", "tag")]),
    }];
    let table = RouteTable::compile(&spec).unwrap();
    let none: Pairs = &[];
    let resolution = sent(&table, "/", "shop.weft.test", (&[("x-tag", "first")], &[("tag", "second")], none));
    assert_eq!(resolution.outcome, rewrite("/tags/second"));
}

/// Where `/go/:path(.*)` with `destination` sends `path`, with the variable `ORIGIN` listed as `origin`, which it must
/// send somewhere.
fn rewritten_to(destination: &str, path: &str, origin: &str) -> String {
    sent_by(destination, path, origin).unwrap_or_else(|| panic!("{destination} sends {path} nowhere"))
}

/// The same, or `None` where the rule is not the path's.
fn sent_by(destination: &str, path: &str, origin: &str) -> Option<String> {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = vec![Rewrite {
        source: "/go/:path(.*)".into(),
        destination: destination.into(),
        when: Conditions::default(),
        env: vec!["ORIGIN".into()],
    }];
    let env = [("ORIGIN".to_owned(), origin.to_owned())].into();
    let request = RouteRequest { path, host: "shop.weft.test", headers: &[], cookies: &[], query: &[] };
    match RouteTable::compile_with(&spec, &env).unwrap().resolve(&request, |_| false).outcome {
        RouteOutcome::Rewrite { destination } => Some(destination),
        RouteOutcome::Serve => None,
        other => panic!("{destination} for {path}: {other:?}"),
    }
}

#[test]
fn a_destination_is_a_path_from_the_root_unless_the_deploy_itself_names_a_url() {
    for (destination, path, expected) in [
        ("/docs/:path*", "/go/intro", "/docs/intro"),
        ("docs/:path*", "/go/intro", "/docs/intro"),
        ("@192.0.2.7/:path*", "/go/v1/users", "/@192.0.2.7/v1/users"),
        (":path*", "/go/@192.0.2.7/latest", "/@192.0.2.7/latest"),
        (":path*", "/go/http://192.0.2.7/latest", "/http://192.0.2.7/latest"),
        ("https://api.example.com/:path*", "/go/v1", "https://api.example.com/v1"),
        ("HTTPS://api.example.com/:path*", "/go/v1", "HTTPS://api.example.com/v1"),
        ("$ORIGIN/:path*", "/go/v1", "https://api.example.com/v1"),
        ("$OTHER/:path*", "/go/v1", "/$OTHER/v1"),
    ] {
        assert_eq!(
            rewritten_to(destination, path, "https://api.example.com"),
            expected,
            "{destination} for {path}"
        );
    }
    assert_eq!(rewritten_to("$ORIGIN/:path*", "/go/v1", "@192.0.2.7"), "/@192.0.2.7/v1");
}

proptest::proptest! {
    #[test]
    fn a_visitor_never_picks_the_host_a_rewrite_names(
        destination in "[a-z@:/.$?#]{0,12}(:path\\*|\\$1)?[a-z@:/.]{0,6}",
        rest in "[a-zA-Z0-9@:/.%\\\\-]{0,24}",
    ) {
        let path = format!("/go/{rest}");
        let Some(sent) = sent_by(&destination, &path, "https://api.example.com") else {
            // Its steps lead out of /go, so it is not the rule's.
            let read = crate::canonical_path::CanonicalPath::of(&path);
            proptest::prop_assert!(!read.as_str().starts_with("/go/"), "{} is not sent", path);
            return Ok(());
        };
        let names_a_url = ["http://", "https://"].iter().any(|scheme| destination.starts_with(scheme));
        proptest::prop_assert!(names_a_url || sent.starts_with('/'), "{} sent {} to {}", destination, rest, sent);
    }
}
