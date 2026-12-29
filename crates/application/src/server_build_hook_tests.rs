//! A Gatsby site built as Vercel builds it (decision 0147), through `run_build`: its hook put in place before its
//! commands run, and the routes it left before those of the build output it wrote.

use std::cell::{Cell, RefCell};

use weft_domain::{BuildHook, OutputOutcome};

use super::*;

const GATSBY: &str = r#"{"scripts": {"build": "gatsby build"}, "dependencies": {"gatsby": "^5.13.0"}}"#;

/// The redirects Weft's hook leaves in `.weft/gatsby.json` once Gatsby's build has run.
const REDIRECTS: &str = r#"{"trailingSlash":"always","pathPrefix":"","redirects":[{"fromPath":"/old/","toPath":"/new/","isPermanent":true}]}"#;

/// Builds a Gatsby site with `hooks`, whose checkout holds what the hook left once anything has opened it once.
fn built(hooks: Option<&PutHook<'_>>, runner: &ScriptedRunner) -> BuildOutcome {
    built_with(hooks, runner, REDIRECTS)
}

/// As `built`, with the hook leaving `routing` as Gatsby's redirects.
fn built_with(hooks: Option<&PutHook<'_>>, runner: &ScriptedRunner, routing: &str) -> BuildOutcome {
    let left = [
        (".vercel/output/config.json", r#"{"version": 3}"#),
        (".vercel/output/static/404.html", "<h1>Not here</h1>"),
        (".weft/gatsby.json", routing),
    ];
    let source = FixtureSource::new("acme/site", &[("package.json", GATSBY)]);
    let opened = Cell::new(0);
    let open = |_: &Path| -> Box<dyn RepoFiles> {
        opened.set(opened.get() + 1);
        let mut files = vec![("package.json", GATSBY)];
        if opened.get() > 1 {
            files.extend(left);
        }
        Box::new(MemoryFiles::new(&files))
    };
    let configs: [&dyn ConfigSource; 2] = [&BuildOutputApi, &VercelJson];
    let dir = TempDir::new("server-build-hook");
    let repo = RepoRef::parse("acme/site").unwrap();
    let env = BTreeMap::new();
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        token: None,
        workdir: dir.path(),
        root: None,
        timeout: Duration::from_secs(60),
        env: &env,
        log: None,
        pushed: false,
        production: true,
        release: ReleaseCommand::First,
        image: "localhost/weft-prj_site",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment::default(),
    };
    let tools = BuildTools {
        source: &source,
        runner,
        release: runner,
        open: &open,
        configs: &configs,
        detector: &PackageJson,
        images: None,
        cache: None,
        toolchains: None,
        say: &|_| {},
        hooks,
        systems: None,
    };
    run_build(&request, &tools)
}

#[test]
fn puts_the_hook_in_place_before_the_build_and_routes_by_what_it_left() {
    let runner = ScriptedRunner::default();
    let put = RefCell::new(Vec::new());
    let hooks = |hook: BuildHook, dir: &Path| {
        put.borrow_mut().push((hook, runner.ran().len(), dir.to_path_buf()));
        Ok(())
    };
    let outcome = built(Some(&hooks), &runner);
    assert_eq!(outcome.result, Ok(()));
    let put = put.into_inner();
    assert_eq!(put.len(), 1, "{put:?}");
    let (hook, ran_before, _) = &put[0];
    assert_eq!((*hook, *ran_before), (BuildHook::Gatsby, 0), "before any command ran");
    assert_eq!(runner.ran(), ["npm install", "npm run build"]);

    let spec = outcome.spec.unwrap();
    assert_eq!(spec.source, ConfigKind::BuildOutput);
    assert_eq!(spec.build.hook, Some(BuildHook::Gatsby));
    let (routes, skipped) = spec.output.unwrap().compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    let at = |path: &str| routes.resolve("GET", path, |file| file == "/404.html").outcome;
    assert_eq!(at("/old/"), OutputOutcome::Redirect { location: "/new/".to_owned(), status: 308 });
    assert_eq!(at("/about"), OutputOutcome::Redirect { location: "/about/".to_owned(), status: 308 });
    assert_eq!(at("/missing/"), OutputOutcome::ErrorPage { file: "/404.html".to_owned(), status: 404 });
}

#[test]
fn fails_a_hooked_build_on_a_server_that_cannot_put_its_hook_in_place() {
    let runner = ScriptedRunner::default();
    let outcome = built(None, &runner);
    assert!(outcome.result.as_ref().is_err_and(|why| why.contains("Gatsby")), "{:?}", outcome.result);
    assert!(runner.ran().is_empty(), "nothing ran: {:?}", runner.ran());

    let refuse = |_: BuildHook, _: &Path| Err("gatsby-node.js: a part of it is a link or a file".to_owned());
    let outcome = built(Some(&refuse), &runner);
    assert_eq!(outcome.result, Err("gatsby-node.js: a part of it is a link or a file".to_owned()));
    assert!(runner.ran().is_empty());
}

#[test]
fn says_which_of_gatsbys_redirects_vercels_routing_would_leave_out() {
    let routing = |second: &str| {
        let fine = r#"{"fromPath":"/old/","toPath":"/new/","isPermanent":true}"#;
        format!(r#"{{"trailingSlash":"always","redirects":[{fine},{second}]}}"#)
    };
    let hooks = |_: BuildHook, _: &Path| Ok(());
    let rewrite = routing(r#"{"fromPath":"/docs/*","toPath":"/new/","statusCode":200}"#);
    let spec = built_with(Some(&hooks), &ScriptedRunner::default(), &rewrite).spec.unwrap();
    let said = spec.warnings.iter().map(|w| w.message.as_str()).collect::<Vec<_>>().join("\n");
    assert!(said.contains("`/docs/*`") && said.contains("none of its redirects with status 200"), "{said}");
    let (routes, _) = spec.output.unwrap().compile();
    let moved = routes.resolve("GET", "/old/", |_| false).outcome;
    assert_eq!(
        moved,
        OutputOutcome::Redirect { location: "/new/".to_owned(), status: 308 },
        "the others are kept"
    );

    let redirect = routing(r#"{"fromPath":"/app/*","toPath":"/app/","isPermanent":true}"#);
    let spec = built_with(Some(&hooks), &ScriptedRunner::default(), &redirect).spec.unwrap();
    let said = spec.warnings.iter().map(|w| w.message.as_str()).collect::<Vec<_>>().join("\n");
    assert!(said.contains("`/app/*`") && said.contains("none of the site's redirects are applied"), "{said}");
    let (routes, _) = spec.output.unwrap().compile();
    assert_eq!(routes.resolve("GET", "/old/", |_| false).outcome, OutputOutcome::NotFound);
}
