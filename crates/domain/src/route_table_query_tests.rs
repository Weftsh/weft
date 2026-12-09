//! A vercel.json rewrite's query: the parameters its destination does not use added to it, and the visitor's query over
//! it (decision 0153).

use super::*;
use crate::ConfigKind;
use crate::deploy_spec::{Redirect, Rewrite};

fn rewrite(source: &str, destination: &str, has: Vec<RouteCondition>) -> Rewrite {
    Rewrite {
        env: Vec::new(),
        source: source.into(),
        destination: destination.into(),
        when: Conditions { has, missing: vec![] },
    }
}

fn table(rewrites: Vec<Rewrite>) -> RouteTable {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = rewrites;
    RouteTable::compile(&spec).unwrap()
}

fn outcome(table: &RouteTable, path: &str, cookies: &[(&str, &str)], query: &[(&str, &str)]) -> RouteOutcome {
    let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    };
    let (cookies, query) = (owned(cookies), owned(query));
    let request =
        RouteRequest { path, host: "shop.weft.test", headers: &[], cookies: &cookies, query: &query };
    table.resolve(&request, |_| false).outcome
}

fn to(destination: &str) -> RouteOutcome {
    RouteOutcome::Rewrite { destination: destination.into() }
}

#[test]
fn a_rewrite_adds_the_parameters_its_destination_does_not_use_to_its_query() {
    let table = table(vec![
        rewrite("/blog/:slug", "/news/$1", vec![]),
        rewrite("/posts/:id", "/api/post?v=2#top", vec![]),
        rewrite("/q/:id/:tab", "/search?id=:id", vec![]),
        rewrite("/p/:id/:tab", "/x/:id", vec![]),
        rewrite("/(.*)", "/teams", vec![has_cookie("team")]),
    ]);
    // `$1` is not a name the destination says, so `slug` is added.
    assert_eq!(outcome(&table, "/blog/hello", &[], &[]), to("/news/hello?slug=hello"));
    // A request carries no fragment: the destination's is left out once it has been read for names.
    assert_eq!(outcome(&table, "/posts/7", &[], &[]), to("/api/post?v=2&id=7"));
    // A parameter its query already names is left as it is; the rest are added.
    assert_eq!(outcome(&table, "/q/7/info", &[], &[]), to("/search?id=7&tab=info"));
    // Once its path says any of them, none is added.
    assert_eq!(outcome(&table, "/p/7/info", &[], &[]), to("/x/7"));
    // What a condition binds is a parameter too; an unnamed segment is not.
    assert_eq!(outcome(&table, "/anything", &[("team", "acme")], &[]), to("/teams?team=acme"));
}

#[test]
fn a_rewrite_whose_fragment_says_a_parameter_adds_none_and_asks_for_no_fragment() {
    let table = table(vec![rewrite("/i/:id", "/item#:id", vec![])]);
    assert_eq!(outcome(&table, "/i/7", &[], &[]), to("/item"));
}

#[test]
fn a_redirect_adds_nothing_to_its_query() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.redirects = vec![Redirect {
        env: Vec::new(),
        source: "/blog/:slug".into(),
        destination: "/news/$1".into(),
        status: 308,
        when: Conditions::default(),
    }];
    let table = RouteTable::compile(&spec).unwrap();
    let location = "/news/hello".to_owned();
    assert_eq!(outcome(&table, "/blog/hello", &[], &[]), RouteOutcome::Redirect { location, status: 308 });
}

#[test]
fn a_rewrite_to_a_function_gives_it_the_visitors_value_of_a_parameter_both_name() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    let files = ["api/users/[id].js".to_owned(), "api/search.js".to_owned()];
    spec.api = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    spec.rewrites = vec![
        rewrite("/find", "/api/search?mode=fast&from=find", vec![]),
        rewrite("/u/:id", "/api/users/:id?mode=fast", vec![]),
    ];
    let table = RouteTable::compile(&spec).unwrap();
    // The router adds `query` over the visitor's own: the visitor's `mode` stays, the destination's `from` is added.
    let function =
        |name: &str, query: &str| RouteOutcome::Function { name: name.into(), query: Some(query.into()) };
    assert_eq!(outcome(&table, "/find", &[], &[("mode", "slow")]), function("api/search", "from=find"));
    assert_eq!(outcome(&table, "/find", &[], &[]), function("api/search", "mode=fast&from=find"));
    // A dynamic segment's value still comes over the visitor's (decision 0135).
    assert_eq!(
        outcome(&table, "/u/7", &[], &[("mode", "slow"), ("id", "9")]),
        function("api/users/[id]", "id=7")
    );
}

fn has_cookie(key: &str) -> RouteCondition {
    RouteCondition { field: "cookie".into(), key: Some(key.into()), value: None, tests: vec![] }
}
