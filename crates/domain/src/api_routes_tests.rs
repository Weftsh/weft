use super::*;
use crate::api_functions::find;

fn routes(paths: &[&str], clean_urls: bool) -> ApiRoutes {
    let files: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
    let found = find(&files).ok().flatten().expect("functions");
    ApiRoutes::compile(&found.api, clean_urls)
}

fn hit(name: &str, query: Option<&str>) -> Option<ApiHit> {
    Some(ApiHit { name: name.to_owned(), query: query.map(str::to_owned) })
}

#[test]
fn finds_a_function_at_its_own_path_as_a_file_is_found() {
    let api = routes(&["api/hello.js", "api/index.ts", "api/v1/index.js", "api/users/[id].js"], false);
    assert_eq!(api.at("/api/hello"), hit("api/hello", None));
    assert_eq!(api.at("/api/hello/"), hit("api/hello", None));
    assert_eq!(api.at("/api"), hit("api/index", None));
    assert_eq!(api.at("/api/"), hit("api/index", None));
    assert_eq!(api.at("/api/index"), hit("api/index", None));
    assert_eq!(api.at("/api/v1"), hit("api/v1/index", None));
    assert_eq!(api.at("/api/hello.js"), None, "the source's name is a route, not the filesystem");
    assert_eq!(api.at("/api/users/[id]"), None, "a dynamic function is reached by its route");
    assert_eq!(api.at("/api/nope"), None);
}

#[test]
fn prefers_a_function_by_its_own_name_over_a_folders_index() {
    let api = routes(&["api/hello.js", "api/hello/index.js"], false);
    assert_eq!(api.at("/api/hello"), hit("api/hello", None));
    assert_eq!(api.at("/api/hello/index"), hit("api/hello/index", None));
}

#[test]
fn reads_a_functions_source_name_as_its_path_and_never_as_its_source() {
    let api = routes(&["api/hello.ts", "api/users/[id].js", "api/py.py"], false);
    assert_eq!(api.routed("/api/hello.ts"), hit("api/hello", None));
    assert_eq!(api.routed("/api/hello.js"), hit("api/hello", None), "any function's extension");
    assert_eq!(api.routed("/api/users/42.js"), hit("api/users/[id]", Some("id=42")));
    assert_eq!(api.routed("/api/hello.txt"), None);
}

#[test]
fn routes_a_dynamic_function_with_its_segments_in_the_query() {
    let api = routes(&["api/users/[id].js", "api/[org]/repos/[repo]/index.ts", "api/[org]/info.js"], false);
    assert_eq!(api.routed("/api/users/42"), hit("api/users/[id]", Some("id=42")));
    assert_eq!(api.routed("/api/users/42/"), None, "a dynamic last segment takes no slash");
    assert_eq!(
        api.routed("/api/acme/repos/weft"),
        hit("api/[org]/repos/[repo]/index", Some("org=acme&repo=weft"))
    );
    assert_eq!(
        api.routed("/api/acme/repos/weft/index.ts"),
        hit("api/[org]/repos/[repo]/index", Some("org=acme&repo=weft"))
    );
    assert_eq!(
        api.routed("/api/acme/repos/weft/"),
        hit("api/[org]/repos/[repo]/index", Some("org=acme&repo=weft"))
    );
    assert_eq!(api.routed("/api/x/info"), hit("api/[org]/info", Some("org=x")));
    assert_eq!(api.routed("/api/x/info/"), hit("api/[org]/info", Some("org=x")));
    assert_eq!(api.routed("/api/x/other"), None);
}

#[test]
fn tries_the_route_with_more_segments_first() {
    let api = routes(&["api/[a].js", "api/x/[b].js"], false);
    assert_eq!(api.routed("/api/x/1"), hit("api/x/[b]", Some("b=1")));
    assert_eq!(api.routed("/api/x"), hit("api/[a]", Some("a=x")));
}

#[test]
fn with_clean_urls_sends_a_source_name_to_the_functions_path() {
    let api = routes(&["api/hello.ts", "api/v1/index.js"], true);
    assert_eq!(api.clean_redirect("/api/hello.ts", false).as_deref(), Some("/api/hello"));
    assert_eq!(api.clean_redirect("/api/hello.ts/", true).as_deref(), Some("/api/hello/"));
    assert_eq!(api.clean_redirect("/api/v1/index.js", false).as_deref(), Some("/api/v1"));
    assert_eq!(api.clean_redirect("/api/v1/index", false).as_deref(), Some("/api/v1"));
    assert_eq!(api.clean_redirect("/api/index", false).as_deref(), Some("/api"));
    assert_eq!(api.clean_redirect("/api/hello", false), None);
    assert_eq!(api.routed("/api/hello.ts"), None, "redirected first, never read as the function");
    let plain = routes(&["api/hello.ts"], false);
    assert_eq!(plain.clean_redirect("/api/hello.ts", false), None);
}

#[test]
fn keeps_everything_under_api_for_the_functions() {
    assert!(ApiRoutes::reserved("/api"));
    assert!(ApiRoutes::reserved("/api/"));
    assert!(ApiRoutes::reserved("/api/hello.js"));
    assert!(!ApiRoutes::reserved("/apis"));
    assert!(!ApiRoutes::reserved("/docs/api"));
}

#[test]
fn gives_a_function_the_query_its_route_adds_over_the_visitors() {
    assert_eq!(merge_query(Some("a=1&id=7"), Some("id=42")).as_deref(), Some("a=1&id=42"));
    assert_eq!(merge_query(None, Some("id=42")).as_deref(), Some("id=42"));
    assert_eq!(merge_query(Some("a=1"), None).as_deref(), Some("a=1"));
    assert_eq!(merge_query(Some("a=1"), Some("")).as_deref(), Some("a=1"));
    assert_eq!(merge_query(None, None), None);
    assert_eq!(merge_query(Some("flag&b=2"), Some("b=3")).as_deref(), Some("flag&b=3"));
}
