//! The variables a route lists, filled as `$NAME` where it sends a request (decision 0154).

use std::collections::BTreeMap;

use crate::deploy_spec::{Redirect, Rewrite};
use crate::{
    BuildOutput, ConfigKind, DeploySpec, OutputOutcome, OutputRoute, OutputStep, RouteEntry, RouteOutcome,
    RouteRequest, RouteTable, Seen, Transform, TransformKey, TransformOp, TransformScope,
};

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| (*n).to_owned()).collect()
}

fn rewrite(source: &str, destination: &str, env: &[&str]) -> Rewrite {
    Rewrite {
        source: source.into(),
        destination: destination.into(),
        when: crate::Conditions::default(),
        env: names(env),
    }
}

fn outcome(table: &RouteTable, path: &str) -> RouteOutcome {
    let request = RouteRequest { path, host: "shop.weft.test", headers: &[], cookies: &[], query: &[] };
    table.resolve(&request, |_| false).outcome
}

#[test]
fn a_rewrite_fills_the_variables_it_lists_and_no_others() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = vec![
        rewrite("/old/:path*", "/$SECTION/:path*", &["SECTION"]),
        rewrite("/both/:path*", "/$SECTION/$OTHER/:path*", &["SECTION"]),
        rewrite("/unset", "/$MISSING/x", &["MISSING"]),
    ];
    let env = values(&[("SECTION", "docs"), ("OTHER", "never")]);
    let table = RouteTable::compile_with(&spec, &env).unwrap();
    let to = |d: &str| RouteOutcome::Rewrite { destination: d.into() };
    assert_eq!(outcome(&table, "/old/a/b"), to("/docs/a/b"));
    // A name the rule does not list is left as written, as is one listed and not set, as Vercel leaves it.
    assert_eq!(outcome(&table, "/both/a"), to("/docs/$OTHER/a"));
    assert_eq!(outcome(&table, "/unset"), to("/$MISSING/x"));
    // Compiled with no variables, nothing is filled.
    assert_eq!(outcome(&RouteTable::compile(&spec).unwrap(), "/old/a"), to("/$SECTION/a"));
}

#[test]
fn a_redirect_fills_its_variables_in_its_location() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.redirects = vec![Redirect {
        source: "/go/:page".into(),
        destination: "$SITE_URL/:page".into(),
        status: 307,
        when: crate::Conditions::default(),
        env: names(&["SITE_URL"]),
    }];
    let table = RouteTable::compile_with(&spec, &values(&[("SITE_URL", "https://example.org")])).unwrap();
    let location = "https://example.org/home".to_owned();
    assert_eq!(outcome(&table, "/go/home"), RouteOutcome::Redirect { location, status: 307 });
}

#[test]
fn a_visitors_value_is_never_read_for_a_variables_name() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = vec![rewrite("/q/:name", "/x/:name", &["SECRET"])];
    let table = RouteTable::compile_with(&spec, &values(&[("SECRET", "hunter2")])).unwrap();
    assert_eq!(outcome(&table, "/q/$SECRET"), RouteOutcome::Rewrite { destination: "/x/$SECRET".into() });
}

fn output(entries: Vec<RouteEntry>, env: &BTreeMap<String, String>) -> crate::OutputRoutes {
    let routes = entries.into_iter().map(OutputRoute::Route).collect();
    let functions = vec!["fn".to_owned()];
    let (routes, skipped) = BuildOutput { routes, functions, ..BuildOutput::default() }.compile_with(env);
    assert!(skipped.is_empty(), "{skipped:?}");
    routes
}

fn walk(routes: &crate::OutputRoutes, path: &str) -> crate::OutputResolution {
    let seen = Seen { host: "acme.example.com".to_owned(), headers: vec![] };
    match routes.begin_seen("GET", path, seen, |_| false) {
        OutputStep::Done(resolution) => resolution,
        OutputStep::Middleware { .. } => panic!("no middleware here"),
    }
}

fn set_header(name: &str, value: &str, env: &[&str]) -> Transform {
    Transform {
        scope: TransformScope::RequestHeaders,
        op: TransformOp::Set,
        key: Some(TransformKey::Named(name.to_owned())),
        args: vec![value.to_owned()],
        fallback: false,
        env: names(env),
    }
}

#[test]
fn a_build_output_route_fills_its_variables_in_its_destination_and_headers_and_a_transform_in_its_arguments()
{
    let route = RouteEntry {
        src: "^/docs/(?<page>.*)$".into(),
        dest: Some("/fn?section=$SECTION&page=$page".into()),
        headers: vec![("x-site".into(), "$SITE_URL".into()), ("x-raw".into(), "$TOKEN".into())],
        transforms: vec![set_header("x-token", "$TOKEN", &["TOKEN"]), set_header("x-site", "$SITE_URL", &[])],
        env: names(&["SECTION", "SITE_URL"]),
        ..RouteEntry::default()
    };
    let env = values(&[("SECTION", "guides"), ("SITE_URL", "https://example.org"), ("TOKEN", "t0k")]);
    let resolution = walk(&output(vec![route], &env), "/docs/intro");
    assert_eq!(resolution.outcome, OutputOutcome::Function("fn".into()));
    assert_eq!(resolution.query.as_deref(), Some("section=guides&page=intro"));
    // The route's list fills its headers; a name only a transform lists is not the route's.
    assert!(resolution.headers.contains(&("x-site".into(), "https://example.org".into())));
    assert!(resolution.headers.contains(&("x-raw".into(), "$TOKEN".into())));
    // A transform fills what its own list names, and nothing the route's list does.
    let args: Vec<&str> = resolution.transforms.iter().map(|t| t.args[0].as_str()).collect();
    assert_eq!(args, ["t0k", "$SITE_URL"]);
}

#[test]
fn what_a_route_captures_wins_over_a_variable_of_the_same_name() {
    let route = RouteEntry {
        src: "^/(?<SECTION>[a-z]+)$".into(),
        dest: Some("/fn?s=$SECTION".into()),
        env: names(&["SECTION"]),
        ..RouteEntry::default()
    };
    let resolution = walk(&output(vec![route], &values(&[("SECTION", "guides")])), "/blog");
    assert_eq!(resolution.query.as_deref(), Some("s=blog"));
}

#[test]
fn a_deploy_hands_the_router_only_the_variables_its_routes_list() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = vec![rewrite("/a", "/$A", &["A"])];
    spec.redirects = vec![Redirect {
        source: "/b".into(),
        destination: "/$B".into(),
        status: 308,
        when: crate::Conditions::default(),
        env: names(&["B", "UNSET"]),
    }];
    let route = RouteEntry {
        src: "^/c$".into(),
        env: names(&["C"]),
        transforms: vec![set_header("x-d", "$D", &["D"])],
        ..RouteEntry::default()
    };
    spec.output = Some(BuildOutput { routes: vec![OutputRoute::Route(route)], ..BuildOutput::default() });
    let all =
        values(&[("A", "1"), ("B", "2"), ("C", "3"), ("D", "4"), ("DATABASE_URL", "postgres://secret")]);
    assert_eq!(spec.route_env(&all), values(&[("A", "1"), ("B", "2"), ("C", "3"), ("D", "4")]));
    assert!(DeploySpec::empty(ConfigKind::Vercel).route_env(&all).is_empty());
}
