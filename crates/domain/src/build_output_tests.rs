use super::*;

fn route(src: &str, dest: Option<&str>) -> OutputRoute {
    OutputRoute::Route(RouteEntry {
        src: src.to_owned(),
        dest: dest.map(str::to_owned),
        ..RouteEntry::default()
    })
}

/// What SvelteKit's Vercel adapter writes: immutable assets cached, files first, everything else to `fn`.
fn sveltekit() -> OutputRoutes {
    let output = BuildOutput {
        routes: vec![
            OutputRoute::Route(RouteEntry {
                src: "/_app/immutable/.+".to_owned(),
                headers: vec![("cache-control".to_owned(), "public, immutable, max-age=31536000".to_owned())],
                ..RouteEntry::default()
            }),
            OutputRoute::Phase("filesystem".to_owned()),
            route("^/?(?:/__data.json)?$", Some("/")),
            route("/.*", Some("/fn")),
        ],
        functions: vec!["fn".to_owned()],
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (compiled, skipped) = output.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    compiled
}

fn files(path: &str) -> bool {
    ["/_app/immutable/start.js", "/index.html", "/robots.txt"].contains(&path)
}

#[test]
fn serves_files_first_and_sends_the_rest_to_the_function() {
    let routes = sveltekit();
    let asset = routes.resolve("GET", "/_app/immutable/start.js", files);
    assert_eq!(asset.outcome, OutputOutcome::Static("/_app/immutable/start.js".to_owned()));
    assert_eq!(asset.headers[0].1, "public, immutable, max-age=31536000");
    assert_eq!(
        routes.resolve("GET", "/robots.txt", files).outcome,
        OutputOutcome::Static("/robots.txt".to_owned())
    );
    assert_eq!(routes.resolve("GET", "/about", files).outcome, OutputOutcome::Function("fn".to_owned()));
    assert_eq!(routes.resolve("POST", "/api/login", files).outcome, OutputOutcome::Function("fn".to_owned()));
    assert_eq!(routes.resolve("GET", "/", files).outcome, OutputOutcome::Static("/index.html".to_owned()));
}

#[test]
fn redirects_and_fills_in_what_the_source_captured() {
    let output = BuildOutput {
        routes: vec![
            OutputRoute::Route(RouteEntry {
                src: "^/old/(?<slug>[^/]+)$".to_owned(),
                status: Some(308),
                headers: vec![("Location".to_owned(), "/new/$slug".to_owned())],
                ..RouteEntry::default()
            }),
            route("^/blog/([^/]+)$", Some("/posts/$1.html")),
        ],
        functions: Vec::new(),
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, _) = output.compile();
    let moved = routes.resolve("GET", "/old/hello", |_| false).outcome;
    assert_eq!(moved, OutputOutcome::Redirect { location: "/new/hello".to_owned(), status: 308 });
    let post = routes.resolve("GET", "/blog/first", |p| p == "/posts/first.html").outcome;
    assert_eq!(post, OutputOutcome::Static("/posts/first.html".to_owned()));
    assert_eq!(routes.resolve("GET", "/nothing", |_| false).outcome, OutputOutcome::NotFound);
}

#[test]
fn leaves_out_a_source_it_cannot_read_and_says_so() {
    let output =
        BuildOutput { routes: vec![route("/(unclosed", None), route("/ok", None)], ..BuildOutput::default() };
    let (_, skipped) = output.compile();
    assert_eq!(skipped.len(), 1, "{skipped:?}");
}

#[test]
fn serves_a_prerendered_page_at_the_path_its_override_names() {
    let output = BuildOutput {
        routes: vec![OutputRoute::Phase("filesystem".to_owned()), route("/.*", Some("/fn"))],
        functions: vec!["fn".to_owned()],
        overrides: vec![FileOverride {
            file: "about.html".to_owned(),
            path: Some("about".to_owned()),
            content_type: Some("text/html; charset=utf-8".to_owned()),
        }],
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, _) = output.compile();
    let files = |p: &str| p == "/about.html";
    let about = routes.resolve("GET", "/about", files).outcome;
    assert_eq!(about, OutputOutcome::Static("/about.html".to_owned()));
    assert_eq!(routes.content_type("/about.html"), Some("text/html; charset=utf-8"));
    let moved = routes.resolve("GET", "/about.html", files).outcome;
    assert_eq!(moved, OutputOutcome::Function("fn".to_owned()), "a moved file is not served at its own path");
}

#[test]
fn fills_in_what_the_source_captured_in_every_header_as_vercel_does() {
    let output = BuildOutput {
        routes: vec![
            OutputRoute::Route(RouteEntry {
                src: "^/((?:[^/]+/)*[^/\\.]+)$".to_owned(),
                status: Some(308),
                headers: vec![("Location".to_owned(), "/$1/".to_owned())],
                ..RouteEntry::default()
            }),
            OutputRoute::Route(RouteEntry {
                src: "^/docs/(?<page>.*)$".to_owned(),
                headers: vec![("x-page".to_owned(), "$page and $1".to_owned())],
                continue_after: true,
                ..RouteEntry::default()
            }),
            OutputRoute::Phase("filesystem".to_owned()),
            OutputRoute::Phase("hit".to_owned()),
            OutputRoute::Route(RouteEntry {
                src: "^/(.*)$".to_owned(),
                headers: vec![("x-file".to_owned(), "$1".to_owned())],
                continue_after: true,
                ..RouteEntry::default()
            }),
        ],
        functions: Vec::new(),
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, _) = output.compile();
    // The router sends the headers a walk gathered, so a redirect's own Location among them is filled in too.
    let moved = routes.resolve("GET", "/about", |_| false);
    assert_eq!(moved.outcome, OutputOutcome::Redirect { location: "/about/".to_owned(), status: 308 });
    assert_eq!(moved.headers, [("Location".to_owned(), "/about/".to_owned())]);
    let page = routes.resolve("GET", "/docs/start/", |p| p == "/docs/start/index.html");
    let filled = [("x-page", "start/ and start/"), ("x-file", "docs/start/")];
    assert_eq!(page.headers, filled.map(|(k, v)| (k.to_owned(), v.to_owned())));
}

#[test]
fn adds_the_hit_phase_headers_only_to_files() {
    let output = BuildOutput {
        routes: vec![
            OutputRoute::Phase("filesystem".to_owned()),
            route("/api/.*", Some("/fn")),
            OutputRoute::Phase("hit".to_owned()),
            OutputRoute::Route(RouteEntry {
                src: "/.*".to_owned(),
                headers: vec![("x-hit".to_owned(), "yes".to_owned())],
                continue_after: true,
                ..RouteEntry::default()
            }),
            OutputRoute::Phase("error".to_owned()),
            OutputRoute::Route(RouteEntry {
                src: "/.*".to_owned(),
                status: Some(500),
                ..RouteEntry::default()
            }),
        ],
        functions: vec!["fn".to_owned()],
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, _) = output.compile();
    let file = routes.resolve("GET", "/logo.svg", |p| p == "/logo.svg");
    assert_eq!(file.headers, [("x-hit".to_owned(), "yes".to_owned())]);
    let api = routes.resolve("GET", "/api/me", |_| false);
    assert_eq!((api.outcome, api.headers.len()), (OutputOutcome::Function("fn".to_owned()), 0));
    let missing = routes.resolve("GET", "/nothing", |_| false).outcome;
    assert_eq!(missing, OutputOutcome::NotFound, "error routes are not followed yet");
}

#[test]
fn a_route_that_does_not_continue_ends_its_phase_only() {
    let output = BuildOutput {
        routes: vec![
            route("/a", Some("/b")),
            route("/b", Some("/c")),
            OutputRoute::Phase("filesystem".to_owned()),
            route("/b", Some("/d")),
        ],
        ..BuildOutput::default()
    };
    let (routes, _) = output.compile();
    let outcome = routes.resolve("GET", "/a", |p| p == "/d").outcome;
    assert_eq!(outcome, OutputOutcome::Static("/d".to_owned()));
}

/// The routes `@sveltejs/adapter-vercel` 5 wrote for a real app: prerendered `/` and `/about`, one server
/// route, one endpoint, and its catch-all, all one function linked under several names.
fn real_sveltekit() -> OutputRoutes {
    let output = BuildOutput {
        routes: vec![
            route("/about", Some("/about/")),
            OutputRoute::Route(RouteEntry {
                src: "/about/".to_owned(),
                status: Some(308),
                headers: vec![("Location".to_owned(), "/about".to_owned())],
                ..RouteEntry::default()
            }),
            OutputRoute::Route(RouteEntry {
                src: "/_app/immutable/.+".to_owned(),
                headers: vec![("cache-control".to_owned(), "public, immutable, max-age=31536000".to_owned())],
                ..RouteEntry::default()
            }),
            OutputRoute::Phase("filesystem".to_owned()),
            route("^/api/hello/?(?:/__data.json)?$", Some("/api/hello")),
            route("^/blog/([^/]+?)/?(?:/__data.json)?$", Some("/blog/[slug]")),
            route("/.*", Some("/![-]/catchall")),
        ],
        functions: [
            "![-]/catchall",
            "api/hello",
            "api/hello/__data.json",
            "blog/[slug]",
            "blog/[slug]/__data.json",
        ]
        .map(str::to_owned)
        .to_vec(),
        overrides: [("index.html", ""), ("about.html", "about")]
            .map(|(file, path)| FileOverride {
                file: file.to_owned(),
                path: Some(path.to_owned()),
                content_type: None,
            })
            .to_vec(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, skipped) = output.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    routes
}

#[test]
fn routes_a_real_sveltekit_build_as_vercel_does() {
    let routes = real_sveltekit();
    let files = |p: &str| ["/index.html", "/about.html", "/_app/immutable/start.js"].contains(&p);
    let at = |path: &str| routes.resolve("GET", path, files).outcome;
    assert_eq!(at("/"), OutputOutcome::Static("/index.html".to_owned()));
    assert_eq!(at("/about"), OutputOutcome::Static("/about.html".to_owned()));
    assert_eq!(at("/about/"), OutputOutcome::Redirect { location: "/about".to_owned(), status: 308 });
    assert_eq!(at("/blog/hello"), OutputOutcome::Function("blog/[slug]".to_owned()));
    assert_eq!(at("/api/hello"), OutputOutcome::Function("api/hello".to_owned()));
    assert_eq!(at("/no/such/page"), OutputOutcome::Function("![-]/catchall".to_owned()));
}

#[test]
fn renders_the_root_with_its_index_function_where_it_is_not_prerendered() {
    // What SvelteKit's Vercel adapter writes for a root it renders on request: `/` and `/__data.json` to `dest: "/"`,
    // which is `functions/index.func`, and everything else to its catch-all (e2e flow 115).
    let output = BuildOutput {
        routes: vec![
            OutputRoute::Phase("filesystem".to_owned()),
            route("^/?(?:/__data.json)?$", Some("/")),
            route("/.*", Some("/![-]/catchall")),
        ],
        functions: ["![-]/catchall", "index", "index/__data.json"].map(str::to_owned).to_vec(),
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, skipped) = output.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    let files = |p: &str| p == "/_app/immutable/start.js";
    let at = |path: &str| routes.resolve("GET", path, files).outcome;
    assert_eq!(at("/"), OutputOutcome::Function("index".to_owned()));
    assert_eq!(at("/__data.json"), OutputOutcome::Function("index".to_owned()));
    assert_eq!(at("/no/such/page"), OutputOutcome::Function("![-]/catchall".to_owned()));
    assert_eq!(at("/_app/immutable/start.js"), OutputOutcome::Static("/_app/immutable/start.js".to_owned()));
}

/// What Next.js writes for its middleware: a route that calls it for the pages its matcher names, then goes on.
fn with_middleware() -> OutputRoutes {
    let output = BuildOutput {
        routes: vec![
            OutputRoute::Route(RouteEntry {
                src: "^/(?:blog|beta)(?:/.*)?$".to_owned(),
                middleware: Some("_middleware".to_owned()),
                continue_after: true,
                headers: vec![("x-seen-by".to_owned(), "the middleware route".to_owned())],
                ..RouteEntry::default()
            }),
            OutputRoute::Phase("filesystem".to_owned()),
            route("/.*", Some("/fn")),
        ],
        functions: vec!["fn".to_owned(), "_middleware".to_owned()],
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    output.compile().0
}

fn pages(path: &str) -> bool {
    ["/about.html", "/about", "/_next/static/app.js"].contains(&path)
}

#[test]
fn stops_for_the_middleware_and_goes_on_from_the_route_after_it() {
    let routes = with_middleware();
    let OutputStep::Middleware { function, walk } = routes.begin("GET", "/blog/hello", pages) else {
        panic!("the middleware is called first");
    };
    assert_eq!(function, "_middleware");
    let OutputStep::Done(resolution) = routes.resume(walk, "GET", None, pages) else {
        panic!("the middleware is called once");
    };
    assert_eq!(resolution.outcome, OutputOutcome::Function("fn".to_owned()));
    assert_eq!(resolution.headers, [("x-seen-by".to_owned(), "the middleware route".to_owned())]);
}

#[test]
fn goes_on_at_the_path_the_middleware_rewrote_to() {
    let routes = with_middleware();
    let OutputStep::Middleware { walk, .. } = routes.begin("GET", "/beta", pages) else {
        panic!("the middleware is called first");
    };
    let OutputStep::Done(resolution) = routes.resume(walk, "GET", Some("/about?from=beta"), pages) else {
        panic!("the middleware is called once");
    };
    assert_eq!(resolution.outcome, OutputOutcome::Static("/about".to_owned()));
}

#[test]
fn leaves_the_middleware_out_where_its_route_does_not_match() {
    let routes = with_middleware();
    let step = routes.begin("GET", "/_next/static/app.js", pages);
    let OutputStep::Done(resolution) = step else { panic!("no middleware outside its matcher") };
    assert_eq!(resolution.outcome, OutputOutcome::Static("/_next/static/app.js".to_owned()));
    assert!(resolution.headers.is_empty());
}

#[test]
fn resolving_without_middleware_goes_on_as_if_it_said_next() {
    let routes = with_middleware();
    assert_eq!(routes.resolve("GET", "/blog/hello", pages).outcome, OutputOutcome::Function("fn".to_owned()));
}

/// The route Next.js 14 writes for middleware with a `matcher`: every path but its static files and images.
const NEXT_MATCHER: &str =
    r"^(?:\/(_next\/data\/[^/]{1,}))?(?:\/((?!_next\/static|_next\/image|favicon.ico).*))(.json)?[\/#\?]?$";

fn nextjs(src: &str) -> (OutputRoutes, Vec<String>) {
    let middleware = OutputRoute::Route(RouteEntry {
        src: src.to_owned(),
        middleware: Some("middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    });
    let routes = vec![middleware, OutputRoute::Phase("filesystem".to_owned()), route("/.*", Some("/fn"))];
    BuildOutput { routes, functions: vec!["fn".to_owned()], ..BuildOutput::default() }.compile()
}

fn calls_the_middleware(routes: &OutputRoutes, path: &str) -> bool {
    matches!(routes.begin("GET", path, |p| p == "_next/static/app.js"), OutputStep::Middleware { .. })
}

#[test]
fn runs_nextjs_middleware_on_the_paths_its_matcher_names_and_not_on_its_assets() {
    let (routes, skipped) = nextjs(NEXT_MATCHER);
    assert!(skipped.is_empty(), "a look-ahead is read, as JavaScript reads it: {skipped:?}");
    assert!(calls_the_middleware(&routes, "/dashboard"));
    assert!(calls_the_middleware(&routes, "/_next/data/build-1/dashboard.json"));
    assert!(!calls_the_middleware(&routes, "/_next/static/app.js"));
    assert!(!calls_the_middleware(&routes, "/favicon.ico"));
}

#[test]
fn a_middleware_route_it_cannot_read_runs_its_middleware_on_every_path_rather_than_none() {
    let (routes, skipped) = nextjs("^/(unclosed");
    assert_eq!(skipped.len(), 1, "and the deploy says so: {skipped:?}");
    assert!(skipped[0].ends_with("so its middleware runs on every path"), "{skipped:?}");
    assert!(calls_the_middleware(&routes, "/dashboard"), "a page it may guard is never served without it");
    assert!(calls_the_middleware(&routes, "/_next/static/app.js"));
}

#[test]
fn reads_look_behind_and_fills_named_captures() {
    let output = BuildOutput {
        routes: vec![route(r"^/(?<lang>en|de)/(?<!/de/)(?<page>.+)$", Some("/fn?lang=$lang&page=$page"))],
        functions: vec!["fn".to_owned()],
        overrides: Vec::new(),
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
    };
    let (routes, skipped) = output.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    let resolution = routes.resolve("GET", "/en/about", |_| false);
    assert_eq!(resolution.outcome, OutputOutcome::Function("fn".to_owned()));
}
