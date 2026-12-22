use super::super::*;

fn compiled(routes: Vec<OutputRoute>, functions: &[&str]) -> OutputRoutes {
    let functions = functions.iter().map(|name| (*name).to_owned()).collect();
    let (compiled, skipped) = BuildOutput { routes, functions, ..BuildOutput::default() }.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    compiled
}

fn function(name: &str) -> OutputOutcome {
    OutputOutcome::Function(name.to_owned())
}

/// What Gatsby's builder writes: a function in `api/`, and pages it renders on request, each at its `index.html`
/// with its page data beside it.
const GATSBY: [&str; 4] = ["api/hello", "about/index.html", "index.html", "page-data/about/page-data.json"];

#[test]
fn answers_a_path_with_the_function_there_as_vercels_filesystem_step_does() {
    let routes = compiled(Vec::new(), &GATSBY);
    let nothing = |_: &str| false;
    for (path, name) in [
        ("/api/hello", "api/hello"),
        ("/api/hello/", "api/hello"),
        ("/about/", "about/index.html"),
        ("/about", "about/index.html"),
        ("/", "index.html"),
        ("/page-data/about/page-data.json", "page-data/about/page-data.json"),
    ] {
        assert_eq!(routes.resolve("GET", path, nothing).outcome, function(name), "{path}");
    }
    assert_eq!(routes.resolve("POST", "/api/hello", nothing).outcome, function("api/hello"));
    assert_eq!(routes.resolve("GET", "/api", nothing).outcome, OutputOutcome::NotFound);
    assert_eq!(routes.resolve("GET", "/missing", nothing).outcome, OutputOutcome::NotFound);
}

#[test]
fn serves_a_file_before_a_function_at_the_same_path() {
    let routes = compiled(Vec::new(), &GATSBY);
    let outcome = routes.resolve("GET", "/about/", |path| path == "/about/index.html").outcome;
    assert_eq!(outcome, OutputOutcome::Static("/about/index.html".to_owned()));
}

#[test]
fn finds_a_function_at_the_path_a_rewrite_leads_to() {
    let rewrite = OutputRoute::Route(RouteEntry {
        src: "^/old-about$".to_owned(),
        dest: Some("/about/".to_owned()),
        ..RouteEntry::default()
    });
    let routes = compiled(vec![OutputRoute::Phase("filesystem".to_owned()), rewrite], &GATSBY);
    assert_eq!(routes.resolve("GET", "/old-about", |_| false).outcome, function("about/index.html"));
}

/// Gatsby's builder's error routes, for a site under `/blog`.
fn error_routes() -> Vec<OutputRoute> {
    let page = |dest: &str| {
        OutputRoute::Route(RouteEntry {
            src: "^(?!/api).*$".to_owned(),
            dest: Some(dest.to_owned()),
            status: Some(404),
            ..RouteEntry::default()
        })
    };
    vec![OutputRoute::Phase("error".to_owned()), page("/blog/404.html"), page("404.html")]
}

#[test]
fn answers_a_miss_with_the_page_the_first_matching_error_route_names() {
    let routes = compiled(error_routes(), &[]);
    let built = |path: &str| ["/blog/404.html", "/404.html", "/blog/index.html"].contains(&path);
    let page = OutputOutcome::ErrorPage { file: "/blog/404.html".to_owned(), status: 404 };
    assert_eq!(routes.resolve("GET", "/blog/nowhere", built).outcome, page);
    assert_eq!(
        routes.resolve("GET", "/blog/", built).outcome,
        OutputOutcome::Static("/blog/index.html".to_owned())
    );
    assert_eq!(routes.resolve("GET", "/api/nowhere", built).outcome, OutputOutcome::NotFound);
}

#[test]
fn leaves_a_miss_to_the_builds_404_when_the_page_its_error_route_names_is_missing() {
    let routes = compiled(error_routes(), &[]);
    let outcome = routes.resolve("GET", "/nowhere", |path| path == "/404.html").outcome;
    assert_eq!(outcome, OutputOutcome::NotFound);
}

/// Two files whose names a request writes with escapes, one served elsewhere: found by what the files are named, though
/// the build's config writes the names as they are and a request never does.
#[test]
fn a_file_with_a_name_a_request_escapes_keeps_its_override() {
    let overridden = |file: &str, path: Option<&str>| FileOverride {
        file: file.to_owned(),
        path: path.map(str::to_owned),
        content_type: Some("text/x-menu".to_owned()),
    };
    let overrides = vec![overridden("caf\u{e9}.html", Some("caf\u{e9}")), overridden("our menu", None)];
    let (routes, _) = BuildOutput { overrides, ..BuildOutput::default() }.compile();
    let exists = |path: &str| ["/caf%C3%A9.html", "/our%20menu"].contains(&path);
    for (path, file) in [("/caf%c3%a9", "/caf%C3%A9.html"), ("/our%20menu", "/our%20menu")] {
        let OutputOutcome::Static(found) = routes.resolve("GET", path, exists).outcome else {
            panic!("no file at {path}")
        };
        assert_eq!((found.as_str(), routes.content_type(&found)), (file, Some("text/x-menu")), "{path}");
    }
    let moved = routes.resolve("GET", "/caf%C3%A9.html", exists).outcome;
    assert_eq!(moved, OutputOutcome::NotFound, "served at its own path no more");
}
