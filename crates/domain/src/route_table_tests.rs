use super::*;
use crate::deploy_spec::{ConfigKind, HeaderRule, Redirect, Rewrite};

fn spec() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.redirects = vec![
        Redirect {
            source: "/old-blog/:slug".into(),
            destination: "/blog/:slug".into(),
            status: 308,
            when: Conditions::default(),
        },
        Redirect {
            source: "/(.*)".into(),
            destination: "/legacy/$1".into(),
            status: 307,
            when: when_query("legacy"),
        },
    ];
    spec.rewrites = vec![
        Rewrite {
            source: "/api/:path*".into(),
            destination: "https://api.example.com/:path*".into(),
            when: Conditions::default(),
        },
        Rewrite {
            source: "/(.*)".into(),
            destination: "/mobile/$1".into(),
            when: when_header("x-mobile", Some("1|yes")),
        },
        Rewrite { source: "/(.*)".into(), destination: "/index.html".into(), when: Conditions::default() },
    ];
    spec.headers = vec![
        HeaderRule {
            source: "/(.*)".into(),
            headers: vec![("X-Frame-Options".into(), "DENY".into())],
            when: Conditions::default(),
        },
        HeaderRule {
            source: "/assets/(.*)".into(),
            headers: vec![("Cache-Control".into(), "immutable".into())],
            when: Conditions::default(),
        },
    ];
    spec
}

fn when_query(key: &str) -> Conditions {
    Conditions {
        has: vec![RouteCondition { field: "query".into(), key: Some(key.into()), value: None }],
        missing: vec![],
    }
}

fn when_header(key: &str, value: Option<&str>) -> Conditions {
    let condition =
        RouteCondition { field: "header".into(), key: Some(key.into()), value: value.map(Into::into) };
    Conditions { has: vec![condition], missing: vec![] }
}

struct Req {
    path: &'static str,
    headers: Vec<(String, String)>,
    query: Vec<(String, String)>,
}

fn get(path: &'static str) -> Req {
    Req { path, headers: vec![], query: vec![] }
}

fn resolve(req: &Req, files: &[&str]) -> Resolution {
    let table = RouteTable::compile(&spec()).unwrap();
    let request = RouteRequest {
        path: req.path,
        host: "shop.weft.test",
        headers: &req.headers,
        cookies: &[],
        query: &req.query,
    };
    table.resolve(&request, |path| files.contains(&path))
}

#[test]
fn redirects_before_anything_else_and_fills_the_destination() {
    let resolution = resolve(&get("/old-blog/hello"), &["/old-blog/hello"]);
    assert_eq!(resolution.outcome, RouteOutcome::Redirect { location: "/blog/hello".into(), status: 308 });
}

#[test]
fn serves_a_file_that_exists_instead_of_rewriting_it() {
    assert_eq!(resolve(&get("/logo.png"), &["/logo.png"]).outcome, RouteOutcome::Serve);
}

#[test]
fn rewrites_in_order_with_the_first_match_winning() {
    assert_eq!(
        resolve(&get("/api/v1/users"), &[]).outcome,
        RouteOutcome::Rewrite { destination: "https://api.example.com/v1/users".into() }
    );
    assert_eq!(
        resolve(&get("/pricing"), &[]).outcome,
        RouteOutcome::Rewrite { destination: "/index.html".into() }
    );
}

#[test]
fn applies_a_route_only_when_its_conditions_hold() {
    let mut mobile = get("/pricing");
    mobile.headers = vec![("x-mobile".into(), "yes".into())];
    assert_eq!(
        resolve(&mobile, &[]).outcome,
        RouteOutcome::Rewrite { destination: "/mobile/pricing".into() }
    );
    mobile.headers = vec![("x-mobile".into(), "no".into())];
    assert_eq!(resolve(&mobile, &[]).outcome, RouteOutcome::Rewrite { destination: "/index.html".into() });

    let mut legacy = get("/a/b");
    legacy.query = vec![("legacy".into(), String::new())];
    assert_eq!(
        resolve(&legacy, &[]).outcome,
        RouteOutcome::Redirect { location: "/legacy/a/b".into(), status: 307 }
    );
}

#[test]
fn adds_every_matching_header_rule_in_order() {
    let headers = resolve(&get("/assets/app.js"), &["/assets/app.js"]).headers;
    assert_eq!(
        headers,
        [
            ("X-Frame-Options".to_owned(), "DENY".to_owned()),
            ("Cache-Control".to_owned(), "immutable".to_owned())
        ]
    );
}

#[test]
fn honours_missing_conditions() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    let when = Conditions {
        has: vec![],
        missing: vec![RouteCondition { field: "cookie".into(), key: Some("session".into()), value: None }],
    };
    spec.redirects =
        vec![Redirect { source: "/app".into(), destination: "/login".into(), status: 307, when }];
    let table = RouteTable::compile(&spec).unwrap();
    let signed_in = [("session".to_owned(), "abc".to_owned())];
    let request = |cookies| RouteRequest { path: "/app", host: "h", headers: &[], cookies, query: &[] };
    assert!(matches!(table.resolve(&request(&[]), |_| false).outcome, RouteOutcome::Redirect { .. }));
    assert_eq!(table.resolve(&request(&signed_in), |_| false).outcome, RouteOutcome::Serve);
}

#[test]
fn refuses_to_compile_a_pattern_it_cannot_match_faithfully() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites =
        vec![Rewrite { source: "/a{b}".into(), destination: "/".into(), when: Conditions::default() }];
    assert!(RouteTable::compile(&spec).is_err());
}
