use super::*;
use crate::deploy_spec::{Conditions, ConfigKind, DeploySpec, HeaderRule, Redirect, Rewrite};
use crate::route_table::{Resolution, RouteOutcome, RouteRequest, RouteTable};

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

/// Create React App's routes, as Vercel's preset writes them.
fn react_scripts() -> DefaultRoutes {
    DefaultRoutes {
        headers: vec![
            PathHeaders {
                src: "/static/(.*)".into(),
                headers: pairs(&[("cache-control", "s-maxage=31536000, immutable")]),
            },
            PathHeaders {
                src: "/service-worker.js".into(),
                headers: pairs(&[("cache-control", "s-maxage=0")]),
            },
        ],
        not_found: vec!["/static/(.*)".into()],
        fallback: Some(Fallback {
            page: "/index.html".into(),
            headers: pairs(&[("cache-control", "s-maxage=0")]),
        }),
    }
}

fn table(routes: DefaultRoutes, edit: impl FnOnce(&mut DeploySpec)) -> RouteTable {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.default_routes = Some(routes);
    edit(&mut spec);
    RouteTable::compile(&spec).expect("compiles")
}

fn resolve(table: &RouteTable, path: &str, files: &[&str]) -> Resolution {
    let request = RouteRequest { path, host: "shop.weft.test", headers: &[], cookies: &[], query: &[] };
    table.resolve(&request, |p| files.contains(&p))
}

fn rewrite(page: &str) -> RouteOutcome {
    RouteOutcome::Rewrite { destination: page.into() }
}

#[test]
fn answers_a_path_no_file_takes_with_a_single_page_apps_index() {
    let spa = DefaultRoutes {
        fallback: Some(Fallback { page: "/index.html".into(), headers: vec![] }),
        ..Default::default()
    };
    let table = table(spa, |_| {});
    let files = ["/index.html", "/logo.png"];
    assert_eq!(resolve(&table, "/settings/profile", &files).outcome, rewrite("/index.html"));
    assert_eq!(
        resolve(&table, "/logo.png", &files).outcome,
        RouteOutcome::Serve,
        "a file is served as it is"
    );
}

#[test]
fn leaves_create_react_apps_missing_static_files_not_found() {
    let table = table(react_scripts(), |_| {});
    let files = ["/index.html", "/static/js/main.1234abcd.js"];
    let found = resolve(&table, "/static/js/main.1234abcd.js", &files);
    assert_eq!(found.outcome, RouteOutcome::Serve);
    assert_eq!(found.headers, pairs(&[("cache-control", "s-maxage=31536000, immutable")]));
    let missing = resolve(&table, "/static/js/gone.js", &files);
    assert_eq!(missing.outcome, RouteOutcome::Serve, "not the page: the build's 404");
    let page = resolve(&table, "/about", &files);
    assert_eq!(page.outcome, rewrite("/index.html"));
    assert_eq!(page.headers, pairs(&[("cache-control", "s-maxage=0")]), "the fallback's own header");
}

#[test]
fn tries_the_deploys_redirects_and_rewrites_before_the_fallback() {
    let table = table(react_scripts(), |spec| {
        spec.redirects = vec![Redirect {
            env: Vec::new(),
            source: "/old".into(),
            destination: "/new".into(),
            status: 308,
            when: Conditions::default(),
        }];
        spec.rewrites = vec![Rewrite {
            env: Vec::new(),
            source: "/docs/(.*)".into(),
            destination: "/docs.html".into(),
            when: Conditions::default(),
        }];
    });
    assert_eq!(
        resolve(&table, "/old", &[]).outcome,
        RouteOutcome::Redirect { location: "/new".into(), status: 308 }
    );
    assert_eq!(resolve(&table, "/docs/intro", &[]).outcome, rewrite("/docs.html"));
    assert_eq!(resolve(&table, "/anything", &[]).outcome, rewrite("/index.html"));
}

#[test]
fn lets_the_deploys_own_headers_replace_the_presets() {
    let table = table(react_scripts(), |spec| {
        spec.headers = vec![HeaderRule {
            source: "/(.*)".into(),
            headers: pairs(&[("cache-control", "no-store")]),
            when: Conditions::default(),
        }];
    });
    // The router sets each in turn, so the last of a name is the one a visitor gets.
    let headers = resolve(&table, "/about", &["/index.html"]).headers;
    assert_eq!(headers.last(), Some(&("cache-control".to_owned(), "no-store".to_owned())));
    let static_file = resolve(&table, "/static/app.js", &["/static/app.js"]).headers;
    assert_eq!(static_file.last(), Some(&("cache-control".to_owned(), "no-store".to_owned())));
}

#[test]
fn calls_the_functions_in_api_before_falling_back() {
    let spa = DefaultRoutes {
        fallback: Some(Fallback { page: "/index.html".into(), headers: vec![] }),
        ..Default::default()
    };
    let table = table(spa, |spec| {
        let files = ["api/hello.ts".to_owned()];
        spec.api = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    });
    assert_eq!(
        resolve(&table, "/api/hello", &[]).outcome,
        RouteOutcome::Function { name: "api/hello".into(), query: None }
    );
    assert_eq!(
        resolve(&table, "/api/nothing", &[]).outcome,
        RouteOutcome::NotFound,
        "Vercel's 404 under /api"
    );
    assert_eq!(resolve(&table, "/cart", &[]).outcome, rewrite("/index.html"));
}

#[test]
fn matches_a_routes_source_against_the_whole_path_as_vercel_does() {
    // Vue's: `^/[^/]*\.(js|txt|ico|json)`, which Vercel ends with `$`.
    let vue = DefaultRoutes {
        headers: vec![PathHeaders {
            src: "^/[^/]*\\.(js|txt|ico|json)".into(),
            headers: pairs(&[("cache-control", "max-age=300")]),
        }],
        ..Default::default()
    };
    let table = table(vue, |_| {});
    assert_eq!(resolve(&table, "/app.js", &["/app.js"]).headers, pairs(&[("cache-control", "max-age=300")]));
    assert!(resolve(&table, "/js/app.js", &["/js/app.js"]).headers.is_empty());
    assert!(resolve(&table, "/app.json.html", &["/app.json.html"]).headers.is_empty());
}

#[test]
fn refuses_a_source_that_is_not_a_regular_expression() {
    let broken = DefaultRoutes { not_found: vec!["/static/(".into()], ..Default::default() };
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.default_routes = Some(broken);
    assert!(RouteTable::compile(&spec).is_err());
}

#[test]
fn keeps_a_deploy_spec_from_before_default_routes_as_it_was() {
    let spec = DeploySpec::empty(ConfigKind::Detected);
    let json = serde_json::to_value(&spec).expect("serializes");
    assert!(json["build"].get("default_routes").is_none(), "nothing written where there are none");
    let routes = react_scripts();
    let back: DefaultRoutes =
        serde_json::from_value(serde_json::to_value(&routes).expect("serializes")).expect("reads");
    assert_eq!(back, routes);
}
