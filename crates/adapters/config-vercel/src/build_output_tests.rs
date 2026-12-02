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
            r#"{"runtime": "nodejs20.x", "handler": "index.js", "launcherType": "Nodejs"}"#,
        ),
        (".vercel/output/functions/fn.func/index.js", "export default (req, res) => res.end('hi');"),
        (
            ".vercel/output/functions/api/edge.func/.vc-config.json",
            r#"{"runtime": "edge", "entrypoint": "index.js"}"#,
        ),
    ])
}

#[test]
fn reads_the_routes_the_static_files_and_the_node_functions() {
    let spec = BuildOutputApi.load(&sveltekit()).unwrap().unwrap();
    assert_eq!(spec.source, ConfigKind::BuildOutput);
    assert_eq!(spec.build.output_directory.as_deref(), Some(".vercel/output/static"));
    let output = spec.output.clone().unwrap();
    assert_eq!(output.functions, ["api/edge", "fn"], "an edge function is run too");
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
