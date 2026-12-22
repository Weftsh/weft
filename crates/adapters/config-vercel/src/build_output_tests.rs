use weft_adapter_fakes::MemoryFiles;
use weft_domain::OutputOutcome;

use super::*;

/// What SvelteKit's Vercel adapter leaves: static files, one Node function, and routes to it.
fn sveltekit() -> MemoryFiles {
    MemoryFiles::new(&[
        (
            ".vercel/output/config.json",
            r#"{"version": 3, "framework": {"version": "2.8.0"}, "overrides": {"about.html": {"path": "about"}}, "routes": [
                {"src": "/_app/immutable/.+", "headers": {"cache-control": "public, immutable, max-age=31536000"}},
                {"handle": "filesystem"},
                {"src": "/.*", "dest": "/fn"}
            ]}"#,
        ),
        (".vercel/output/static/favicon.png", "png"),
        (".vercel/output/static/about.html", "<h1>About</h1>"),
        (
            ".vercel/output/functions/fn.func/.vc-config.json",
            r#"{"runtime": "nodejs20.x", "handler": "index.js", "launcherType": "Nodejs", "maxDuration": 25, "supportsCancellation": true}"#,
        ),
        (".vercel/output/functions/fn.func/index.js", "export default (req, res) => res.end('hi');"),
        (
            ".vercel/output/functions/api/edge.func/.vc-config.json",
            r#"{"runtime": "edge", "entrypoint": "index.js"}"#,
        ),
    ])
}

/// A build output whose functions are given to the runtimes named, by path.
fn functions_on(runtimes: &[(&str, &str)]) -> DeploySpec {
    let mut files = vec![(".vercel/output/config.json".to_owned(), r#"{"version": 3}"#.to_owned())];
    for (name, runtime) in runtimes {
        let config = format!(r#"{{"runtime": "{runtime}", "handler": "index.js"}}"#);
        files.push((format!(".vercel/output/functions/{name}.func/.vc-config.json"), config));
        files.push((
            format!(".vercel/output/functions/{name}.func/index.js"),
            "export default () => {}".to_owned(),
        ));
    }
    let files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect();
    BuildOutputApi.load(&MemoryFiles::new(&files)).unwrap().unwrap()
}

#[test]
fn runs_the_functions_it_gives_to_bun_on_bun() {
    let spec = functions_on(&[("api", "bun1.x"), ("edge", "edge")]);
    assert_eq!(spec.output.as_ref().unwrap().bun, ["api"]);
    assert!(!spec.warnings.iter().any(|w| w.key == "functions/api.func"), "{:?}", spec.warnings);
    let command = spec.web().map(|web| web.command.as_str());
    assert_eq!(command, Some(weft_domain::OUTPUT_HOST_BUN_COMMAND), "no function of it asks for Node");

    let mixed = functions_on(&[("api", "bun1.x"), ("fn", "nodejs22.x")]);
    assert_eq!(mixed.output.as_ref().unwrap().bun, ["api"]);
    let command = mixed.web().map(|web| web.command.as_str());
    assert_eq!(command, Some(HOST_COMMAND), "Node's function keeps the host on Node, with Bun beside it");

    let node = functions_on(&[("fn", "nodejs22.x")]);
    assert!(node.output.as_ref().unwrap().bun.is_empty());
    assert_eq!(node.web().map(|web| web.command.as_str()), Some(HOST_COMMAND));
}

#[test]
fn reads_the_routes_the_static_files_and_the_node_functions() {
    let spec = BuildOutputApi.load(&sveltekit()).unwrap().unwrap();
    assert_eq!(spec.source, ConfigKind::BuildOutput);
    assert_eq!(spec.build.output_directory, Some(".vercel/output/static".into()));
    let output = spec.output.clone().unwrap();
    assert_eq!(output.functions, ["api/edge", "fn"], "an edge function is run too");
    let limits: Vec<(&str, u64)> = output.time_limits.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(limits, [("fn", 25)], "the time limit its own .vc-config.json sets");
    assert_eq!(output.cancels.iter().collect::<Vec<_>>(), ["fn"], "and that it stops as its visitor leaves");
    assert_eq!(spec.web().map(|s| s.command.as_str()), Some(HOST_COMMAND));
    let (routes, skipped) = output.compile();
    assert!(skipped.is_empty());
    let exists = |p: &str| ["/favicon.png", "/about.html"].contains(&p);
    assert_eq!(
        routes.resolve("GET", "/favicon.png", exists).outcome,
        OutputOutcome::Static("/favicon.png".to_owned())
    );
    assert_eq!(
        routes.resolve("GET", "/about", exists).outcome,
        OutputOutcome::Static("/about.html".to_owned())
    );
    assert_eq!(routes.resolve("GET", "/blog", exists).outcome, OutputOutcome::Function("fn".to_owned()));
}

#[test]
fn names_what_it_does_not_run_yet() {
    let spec = BuildOutputApi.load(&sveltekit()).unwrap().unwrap();
    let warned: Vec<&str> = spec.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(warned, ["functions/api/edge.func"]);
}

#[test]
fn is_nothing_without_a_build_output_and_refuses_another_version() {
    assert_eq!(BuildOutputApi.load(&MemoryFiles::new(&[("vercel.json", "{}")])).unwrap(), None);
    let old = MemoryFiles::new(&[(".vercel/output/config.json", r#"{"version": 2}"#)]);
    assert!(BuildOutputApi.load(&old).is_err());
}

#[test]
fn reads_a_routes_middleware_and_warns_of_nothing_it_uses() {
    let files = MemoryFiles::new(&[
        (
            ".vercel/output/config.json",
            r#"{"version": 3, "routes": [
                {"src": "^/(?:blog|beta)(?:/.*)?$", "middlewarePath": "_middleware", "middlewareRawSrc": ["/blog/:path*"],
                 "override": true, "continue": true},
                {"handle": "filesystem"},
                {"src": "/.*", "dest": "/fn"}
            ]}"#,
        ),
        (
            ".vercel/output/functions/fn.func/.vc-config.json",
            r#"{"runtime": "nodejs20.x", "handler": "index.js"}"#,
        ),
        (
            ".vercel/output/functions/_middleware.func/.vc-config.json",
            r#"{"runtime": "edge", "entrypoint": "index.js"}"#,
        ),
    ]);
    let spec = BuildOutputApi.load(&files).unwrap().unwrap();
    let output = spec.output.clone().unwrap();
    let Some(OutputRoute::Route(first)) = output.routes.first() else {
        panic!("the middleware's route is read")
    };
    assert_eq!(first.middleware.as_deref(), Some("_middleware"));
    let warned: Vec<&str> = spec.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(warned, ["functions/_middleware.func"], "only that it runs under Node");
}

#[test]
fn says_on_the_deploy_which_routes_the_router_cannot_read() {
    let files = MemoryFiles::new(&[(
        ".vercel/output/config.json",
        r#"{"version": 3, "routes": [
            {"src": "^/(?!_next/static).*$", "middlewarePath": "_middleware", "continue": true},
            {"src": "^/(unclosed$", "middlewarePath": "_middleware", "continue": true},
            {"src": "^/(unclosed$", "dest": "/"}
        ]}"#,
    )]);
    let spec = BuildOutputApi.load(&files).unwrap().unwrap();
    let said: Vec<&str> =
        spec.warnings.iter().filter(|w| w.key == "routes").map(|w| w.message.as_str()).collect();
    assert_eq!(said.len(), 2, "a look-ahead is read: {said:?}");
    assert!(said[0].contains("`^/(unclosed$`") && said[0].ends_with("so its middleware runs on every path"));
    assert!(said[1].contains("`^/(unclosed$`") && !said[1].contains("middleware"));
}

#[test]
fn reads_the_variables_a_route_fills_and_says_what_it_cannot_read() {
    let files = MemoryFiles::new(&[(
        ".vercel/output/config.json",
        r#"{"version": 3, "routes": [
            {"src": "^/docs/(.*)$", "dest": "$DOCS_ORIGIN/$1", "headers": {"x-site": "$SITE"}, "env": ["DOCS_ORIGIN", "SITE"]},
            {"src": "^/a$", "dest": "/$A", "env": "A"},
            {"src": "^/b$", "dest": "/$B", "env": ["B", "B.C"]}
        ]}"#,
    )]);
    let spec = BuildOutputApi.load(&files).unwrap().unwrap();
    let envs: Vec<Vec<String>> = spec
        .output
        .iter()
        .flat_map(|output| &output.routes)
        .filter_map(|route| match route {
            OutputRoute::Route(entry) => Some(entry.env.clone()),
            OutputRoute::Phase(_) => None,
        })
        .collect();
    assert_eq!(envs, [vec!["DOCS_ORIGIN".to_owned(), "SITE".to_owned()], vec![], vec!["B".to_owned()]]);
    let said: Vec<(&str, &str)> =
        spec.warnings.iter().map(|w| (w.key.as_str(), w.message.as_str())).collect();
    assert_eq!(
        said,
        [
            ("routes[1].env", "not a list of names: the route fills no variables"),
            ("routes[2].env", "`B.C` is not a name `$` can say, so it is never filled"),
        ]
    );
}

/// A build output with links in `functions/` that lead back above themselves, as a build script can leave them: every
/// folder there holds two such links and one function. Counts what is listed and fails once that is out of hand.
struct Looped {
    files: MemoryFiles,
    listed: std::cell::Cell<usize>,
}

impl RepoFiles for Looped {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.read(path)
    }

    fn exists(&self, path: &str) -> bool {
        self.files.exists(path)
    }

    fn list(&self, dir: &str) -> Vec<String> {
        self.listed.set(self.listed.get() + 1);
        assert!(self.listed.get() < 1_000, "still walking after 1,000 folders, now in {dir}");
        ["again", "back", "fn.func"].map(str::to_owned).to_vec()
    }

    fn parent(&self) -> Option<Box<dyn RepoFiles + '_>> {
        None
    }
}

#[test]
fn a_folder_of_functions_that_leads_back_into_itself_fails_the_deploy_and_is_not_walked_for_ever() {
    let files = MemoryFiles::new(&[(FILE, r#"{"version": 3}"#)]);
    let refused = BuildOutputApi.load(&Looped { files, listed: std::cell::Cell::new(0) }).unwrap_err();
    assert!(refused.to_string().contains("functions/ goes more than 32 folders deep"), "{refused}");
}

#[test]
fn reads_a_function_as_deep_as_a_site_nests_them() {
    let nested = vec!["a"; LIMITS.deep - 1].join("/");
    let path = format!(".vercel/output/functions/{nested}/page.func/index.js");
    let spec = BuildOutputApi.load(&MemoryFiles::new(&[(FILE, r#"{"version": 3}"#), (&path, "")])).unwrap();
    assert_eq!(spec.unwrap().output.unwrap().functions, [format!("{nested}/page")]);
}
