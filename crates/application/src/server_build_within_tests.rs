//! A site whose preset can say where in its output directory its files are only once the build has run (decision
//! 0145), through `run_build`.

use super::*;

/// Builds acme/shop, whose checkout holds `before`, and `after` too once anything has opened it once: what the build
/// wrote.
fn built(before: &[(&'static str, &'static str)], after: &[(&'static str, &'static str)]) -> BuildOutcome {
    let source = FixtureSource::new("acme/shop", before);
    let opened = std::cell::Cell::new(0);
    let open = |_: &Path| -> Box<dyn RepoFiles> {
        opened.set(opened.get() + 1);
        let mut files = before.to_vec();
        if opened.get() > 1 {
            files.extend_from_slice(after);
        }
        Box::new(MemoryFiles::new(&files))
    };
    let dir = TempDir::new("server-build-within");
    let repo = RepoRef::parse("acme/shop").unwrap();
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
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment::default(),
    };
    let runner = ScriptedRunner::default();
    let tools = BuildTools {
        source: &source,
        runner: &runner,
        release: &runner,
        open: &open,
        configs: &CONFIGS,
        detector: &PackageJson,
        images: None,
        cache: None,
        toolchains: None,
        say: &|_| {},
        hooks: None,
        systems: None,
    };
    run_build(&request, &tools)
}

const ANGULAR: &str = r#"{"scripts": {"build": "ng build"}, "devDependencies": {"@angular/cli": "19"}}"#;

#[test]
fn serves_the_browser_folder_an_angular_build_leaves_in_its_projects_folder() {
    let after = [("dist/shop/browser/index.html", "<h1>shop</h1>"), ("dist/shop/server/server.mjs", "")];
    let spec = built(&[("package.json", ANGULAR)], &after).spec.unwrap();
    assert_eq!(spec.build.output_directory, Some("dist/shop/browser".into()));
    assert_eq!(spec.build.output_within, None, "settled, so never kept");
}

#[test]
fn keeps_the_output_directory_a_deploy_file_names_as_it_is() {
    let config = r#"{"outputDirectory": "dist"}"#;
    let after = [("dist/shop/browser/index.html", "<h1>shop</h1>")];
    let spec = built(&[("package.json", ANGULAR), ("vercel.json", config)], &after).spec.unwrap();
    assert_eq!(spec.build.output_directory, Some("dist".into()));
}
