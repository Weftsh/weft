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

/// A static site with functions in `api/`, and the rewrites single-page apps write.
fn with_functions(rewrites: &[(&str, &str)], clean_urls: bool) -> RouteTable {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    let files: Vec<String> = ["api/hello.ts", "api/index.js", "api/users/[id].js", "api/post.js"]
        .iter()
        .map(|file| (*file).to_owned())
        .collect();
    spec.api = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    spec.rewrites = rewrites
        .iter()
        .map(|(source, destination)| Rewrite {
            source: (*source).into(),
            destination: (*destination).into(),
            when: Conditions::default(),
        })
        .collect();
    spec.url_style.clean_urls = clean_urls;
    RouteTable::compile(&spec).expect("compiles")
}

fn at(table: &RouteTable, path: &str, files: &[&str]) -> RouteOutcome {
    let request = RouteRequest { path, host: "x", headers: &[], cookies: &[], query: &[] };
    table.resolve(&request, |p| files.contains(&p)).outcome
}

fn function(name: &str, query: Option<&str>) -> RouteOutcome {
    RouteOutcome::Function { name: name.into(), query: query.map(str::to_owned) }
}

#[test]
fn calls_a_function_in_api_at_its_path_and_never_serves_its_source() {
    let table = with_functions(&[], false);
    assert_eq!(at(&table, "/api/hello", &[]), function("api/hello", None));
    assert_eq!(at(&table, "/api", &[]), function("api/index", None));
    assert_eq!(at(&table, "/api/hello.ts", &[]), function("api/hello", None));
    assert_eq!(at(&table, "/api/users/42", &[]), function("api/users/[id]", Some("id=42")));
    assert_eq!(at(&table, "/api/nothing", &[]), RouteOutcome::NotFound);
    assert_eq!(at(&table, "/api/data.json", &[]), RouteOutcome::NotFound, "nothing under /api is a file");
    assert_eq!(at(&table, "/", &["/"]), RouteOutcome::Serve);
    assert_eq!(at(&table, "/about", &[]), RouteOutcome::Serve);
}

#[test]
fn keeps_vercels_order_a_file_then_a_function_then_the_rewrites_then_the_dynamic_routes() {
    let spa = with_functions(&[("/(.*)", "/index.html")], false);
    assert_eq!(at(&spa, "/api/hello", &["/index.html"]), function("api/hello", None), "in the filesystem");
    assert_eq!(
        at(&spa, "/api/users/42", &["/index.html"]),
        RouteOutcome::Rewrite { destination: "/index.html".into() },
        "a catch-all rewrite comes before a dynamic function's route, as on Vercel"
    );
    let careful = with_functions(&[("/((?!api/).*)", "/index.html")], false);
    assert_eq!(at(&careful, "/api/users/42", &["/index.html"]), function("api/users/[id]", Some("id=42")));
    assert_eq!(
        at(&careful, "/dashboard", &["/index.html"]),
        RouteOutcome::Rewrite { destination: "/index.html".into() }
    );
}

#[test]
fn a_rewrite_to_a_function_calls_it_with_what_the_rewrite_adds_to_the_query() {
    let table = with_functions(
        &[("/u/:id", "/api/users/:id?from=u"), ("/blog/:slug", "/api/post?slug=:slug"), ("/(.*)", "/api")],
        false,
    );
    assert_eq!(at(&table, "/u/7", &[]), function("api/users/[id]", Some("from=u&id=7")));
    assert_eq!(at(&table, "/blog/hi", &[]), function("api/post", Some("slug=hi")));
    assert_eq!(at(&table, "/anything/else", &[]), function("api/index", None));
    let to_a_file = with_functions(&[("/(.*)", "/api/hello")], false);
    assert_eq!(
        at(&to_a_file, "/x", &["/api/hello"]),
        RouteOutcome::Rewrite { destination: "/api/hello".into() },
        "a file comes first"
    );
}

#[test]
fn with_clean_urls_redirects_a_functions_source_name_to_its_path() {
    let table = with_functions(&[], true);
    assert_eq!(
        at(&table, "/api/hello.ts", &[]),
        RouteOutcome::Redirect { location: "/api/hello".into(), status: 308 }
    );
    assert_eq!(at(&table, "/api/hello", &[]), function("api/hello", None));
}

#[test]
fn calls_the_functions_beside_a_server_and_leaves_every_other_path_to_it() {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    let files = ["api/hello.ts".to_owned(), "api/users/[id].js".to_owned()];
    spec.api_in_server = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    let table = RouteTable::compile(&spec).expect("compiles");
    assert_eq!(at(&table, "/api/hello", &[]), function("api/hello", None));
    assert_eq!(at(&table, "/api/users/42", &[]), function("api/users/[id]", Some("id=42")));
    assert_eq!(
        at(&table, "/api/nothing", &[]),
        RouteOutcome::NotFound,
        "Vercel's 404 under /api comes first"
    );
    assert_eq!(at(&table, "/hi", &[]), RouteOutcome::Serve, "the server answers the rest");
}

#[test]
fn leaves_the_rest_of_api_to_nextjs_whose_own_api_routes_answer_there() {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    let files = ["api/hello.ts".to_owned(), "api/users/[id].js".to_owned()];
    spec.api_in_server = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    if let Some(api) = spec.api_in_server.as_mut() {
        api.rest_to_app = true;
    }
    let table = RouteTable::compile(&spec).expect("compiles");
    assert_eq!(at(&table, "/api/hello", &[]), function("api/hello", None), "a function in api/ comes first");
    assert_eq!(at(&table, "/api/users/42", &[]), function("api/users/[id]", Some("id=42")));
    assert_eq!(at(&table, "/api/auth/session", &[]), RouteOutcome::Serve, "Next.js's own route");
    assert_eq!(at(&table, "/api", &[]), RouteOutcome::Serve);
}
