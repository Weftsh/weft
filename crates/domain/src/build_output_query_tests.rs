use crate::{
    BuildOutput, OutputOutcome, OutputRoute, OutputRoutes, OutputStep, RouteEntry, Transform, TransformKey,
    TransformOp, TransformScope, merge_query,
};

#[test]
fn the_visitors_parameters_win_a_clash_and_the_routes_fill_the_rest() {
    // As the router gives a function its query: the routes' added under the visitor's own.
    let both = merge_query(Some("__pathname=/a&page=1"), Some("page=2&utm=x"));
    assert_eq!(both.as_deref(), Some("__pathname=/a&page=2&utm=x"));
    assert_eq!(merge_query(Some("__pathname=/a"), None).as_deref(), Some("__pathname=/a"));
    // Encoded another way, a name is another parameter, which `allowQuery` does not read as the one it decodes to.
    let encoded = merge_query(Some("__pathname=/a"), Some("%5F%5Fpathname=/b"));
    assert_eq!(encoded.as_deref(), Some("__pathname=/a&%5F%5Fpathname=/b"));
}

fn routes(entries: &[(&str, &str)], functions: &[&str]) -> OutputRoutes {
    let routes = entries
        .iter()
        .map(|(src, dest)| {
            let (src, dest) = ((*src).to_owned(), Some((*dest).to_owned()));
            OutputRoute::Route(RouteEntry { src, dest, continue_after: true, ..RouteEntry::default() })
        })
        .collect();
    let functions = functions.iter().map(|f| (*f).to_owned()).collect();
    BuildOutput { routes, functions, ..BuildOutput::default() }.compile().0
}

#[test]
fn a_function_is_given_the_query_its_route_adds() {
    let isr = routes(&[("^(/blog/[^/]+?)$", "/blog/[slug]?__pathname=$1")], &["blog/[slug]"]);
    let resolution = isr.resolve("GET", "/blog/hello", |_| false);
    assert_eq!(resolution.outcome, OutputOutcome::Function("blog/[slug]".to_owned()));
    assert_eq!(resolution.query.as_deref(), Some("__pathname=/blog/hello"));
    assert_eq!(isr.resolve("GET", "/elsewhere", |_| false).query, None);
}

#[test]
fn an_earlier_destinations_parameter_wins_over_a_later_ones() {
    let entries = [("^/a$", "/b?from=a&x=1"), ("^/b$", "/fn?from=b&y=2")];
    let resolution = routes(&entries, &["fn"]).resolve("GET", "/a", |_| false);
    assert_eq!(resolution.outcome, OutputOutcome::Function("fn".to_owned()));
    assert_eq!(resolution.query.as_deref(), Some("y=2&from=a&x=1"));
}

/// SvelteKit's Vercel adapter's first route, which takes a visitor's own `__pathname` away.
fn sveltekit_isr() -> OutputRoutes {
    let delete = Transform {
        env: Vec::new(),
        scope: TransformScope::RequestQuery,
        op: TransformOp::Delete,
        key: Some(TransformKey::Named("__pathname".to_owned())),
        args: Vec::new(),
        fallback: false,
    };
    let strip = RouteEntry {
        src: ".*".to_owned(),
        continue_after: true,
        transforms: vec![delete],
        ..RouteEntry::default()
    };
    let isr = RouteEntry {
        src: "^(/blog/[^/]+?)$".to_owned(),
        dest: Some("/blog/[slug]?__pathname=$1".to_owned()),
        ..RouteEntry::default()
    };
    let routes = vec![OutputRoute::Route(strip), OutputRoute::Route(isr)];
    BuildOutput { routes, functions: vec!["blog/[slug]".to_owned()], ..BuildOutput::default() }.compile().0
}

#[test]
fn a_visitors_own_pathname_is_taken_away_before_the_route_names_the_page() {
    let routes = sveltekit_isr();
    for asked in
        ["/blog/hello?__pathname=/blog/other&page=2", "/blog/hello?page=2&%5F%5Fpathname=/blog/other"]
    {
        let resolution = routes.resolve("GET", asked, |_| false);
        assert_eq!(resolution.outcome, OutputOutcome::Function("blog/[slug]".to_owned()), "{asked}");
        assert_eq!(resolution.query.as_deref(), Some("__pathname=/blog/hello&page=2"), "{asked}");
    }
    assert_eq!(
        routes.resolve("GET", "/blog/hello?", |_| false).query.as_deref(),
        Some("__pathname=/blog/hello")
    );
}

fn transform(scope: TransformScope, op: TransformOp, key: Option<&str>, args: &[&str]) -> Transform {
    let key = key.map(|key| TransformKey::Named(key.to_owned()));
    let args = args.iter().map(|arg| (*arg).to_owned()).collect();
    Transform { env: Vec::new(), scope, op, key, args, fallback: false }
}

fn entry(src: &str, dest: Option<&str>, transforms: Vec<Transform>) -> OutputRoute {
    let (src, continue_after) = (src.to_owned(), dest.is_none());
    let dest = dest.map(str::to_owned);
    OutputRoute::Route(RouteEntry { src, dest, continue_after, transforms, ..RouteEntry::default() })
}

fn compiled(routes: Vec<OutputRoute>) -> OutputRoutes {
    let functions = vec!["fn".to_owned(), "_middleware".to_owned()];
    let (routes, skipped) = BuildOutput { routes, functions, ..BuildOutput::default() }.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    routes
}

#[test]
fn gathers_the_header_transforms_of_each_matching_route_in_order_its_captures_filled() {
    let tag = transform(TransformScope::RequestHeaders, TransformOp::Set, Some("x-slug"), &["$slug"]);
    let hide = transform(TransformScope::ResponseHeaders, TransformOp::Delete, Some("x-powered-by"), &[]);
    let elsewhere = transform(TransformScope::RequestHeaders, TransformOp::Append, Some("x-never"), &["1"]);
    let routes = compiled(vec![
        entry("^/(?<slug>[^/]+)$", None, vec![tag]),
        entry("^/admin$", None, vec![elsewhere]),
        entry(".*", None, vec![hide.clone()]),
        entry("^/(.*)$", Some("/fn"), Vec::new()),
    ]);
    let resolution = routes.resolve("GET", "/hello?q=1", |_| false);
    assert_eq!(resolution.outcome, OutputOutcome::Function("fn".to_owned()));
    let filled = transform(TransformScope::RequestHeaders, TransformOp::Set, Some("x-slug"), &["hello"]);
    assert_eq!(resolution.transforms, [filled, hide]);
    assert_eq!(resolution.query.as_deref(), Some("q=1"));
}

#[test]
fn a_file_is_given_the_transforms_of_the_hit_routes_that_match_it() {
    let cache =
        transform(TransformScope::ResponseHeaders, TransformOp::Set, Some("cache-control"), &["no-store"]);
    let routes = compiled(vec![
        OutputRoute::Phase("filesystem".to_owned()),
        OutputRoute::Phase("hit".to_owned()),
        entry("^/feed\\.xml$", None, vec![cache.clone()]),
    ]);
    let resolution = routes.resolve("GET", "/feed.xml", |path| path == "/feed.xml");
    assert_eq!(resolution.outcome, OutputOutcome::Static("/feed.xml".to_owned()));
    assert_eq!(resolution.transforms, [cache]);
    assert!(routes.resolve("GET", "/other.xml", |path| path == "/other.xml").transforms.is_empty());
}

#[test]
fn a_route_sets_the_path_its_function_is_given() {
    let inner = transform(TransformScope::RequestPath, TransformOp::Set, None, &["/inner/$1"]);
    let routes =
        compiled(vec![entry("^/docs/(.*)$", None, vec![inner]), entry(".*", Some("/fn"), Vec::new())]);
    let resolution = routes.resolve("GET", "/docs/start", |_| false);
    assert_eq!(resolution.outcome, OutputOutcome::Function("fn".to_owned()));
    assert_eq!(resolution.path.as_deref(), Some("/inner/start"));
    assert_eq!(routes.resolve("GET", "/elsewhere", |_| false).path, None);
}

#[test]
fn the_middleware_sees_the_header_transforms_before_it_once_and_its_rewrite_is_the_request() {
    let seen = transform(TransformScope::RequestHeaders, TransformOp::Append, Some("x-before"), &["1"]);
    let after = transform(TransformScope::RequestHeaders, TransformOp::Set, Some("x-after"), &["1"]);
    let gone = transform(TransformScope::ResponseHeaders, TransformOp::Delete, Some("server"), &[]);
    let middleware = RouteEntry {
        src: ".*".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    };
    let routes = compiled(vec![
        entry(".*", None, vec![seen.clone(), gone.clone()]),
        OutputRoute::Route(middleware),
        entry(".*", None, vec![after.clone()]),
        entry("^/(.*)$", Some("/fn?from=route"), Vec::new()),
    ]);
    let OutputStep::Middleware { mut walk, .. } = routes.begin("GET", "/beta?asked=1", |_| false) else {
        panic!("the middleware is called first");
    };
    assert_eq!(walk.take_request_transforms(), [seen]);
    assert_eq!(walk.response_transforms(), std::slice::from_ref(&gone));
    let OutputStep::Done(resolution) = routes.resume(walk, "GET", Some("/about?lang=en"), |_| false) else {
        panic!("the middleware is called once");
    };
    assert_eq!(resolution.transforms, [gone, after]);
    assert_eq!(resolution.path.as_deref(), Some("/about"));
    assert_eq!(resolution.query.as_deref(), Some("from=route&lang=en"));
}

#[test]
fn a_destination_that_is_another_sites_address_ends_the_walk_there() {
    let entries = [("^/api/(.*)$", "https://api.example.com/v1/$1?key=ours&page=1"), ("^/(.*)$", "/fn")];
    let resolution = routes(&entries, &["fn"]).resolve("POST", "/api/users?page=2", |_| false);
    let url = "https://api.example.com/v1/users?key=ours&page=1".to_owned();
    assert_eq!(resolution.outcome, OutputOutcome::Elsewhere(url));
    assert_eq!(
        resolution.query.as_deref(),
        Some("key=ours&page=2"),
        "the visitor's parameter over the route's"
    );
    // Never one a visitor's own path names.
    let asked =
        routes(&[("^/(.*)$", "$1")], &["fn"]).resolve("GET", "/https://api.example.com/v1", |_| false);
    assert_eq!(asked.outcome, OutputOutcome::NotFound);
}
