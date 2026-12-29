use std::path::PathBuf;

use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{BuildOutputApi, VercelJson};
use weft_adapter_fakes::{FixtureSource, MemoryFiles, ScriptedRunner};
use weft_adapter_frameworks::PackageJson;
use weft_domain::{ConfigKind, RootDirectory};
use weft_ports::SourceError;
use weft_testkit::TempDir;

use super::*;

const CONFIGS: [&dyn ConfigSource; 2] = [&VercelJson, &Procfile];

/// Where the builds here are logged.
const LOG: &str = "/data/builds/prj_shop/rev_1.build.log";

/// Reads the checkout from disk, as the agent does, through the fake's files written there.
fn open(dir: &Path) -> Box<dyn RepoFiles> {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let files: Vec<(String, String)> = ["vercel.json", "Procfile", "package.json"]
        .iter()
        .filter_map(|name| read(name).map(|t| ((*name).to_owned(), t)))
        .collect();
    let pairs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    Box::new(MemoryFiles::new(&pairs))
}

fn build(source: &FixtureSource, runner: &ScriptedRunner) -> BuildOutcome {
    build_with(source, runner, &BTreeMap::new())
}

fn build_in(source: &FixtureSource, runner: &ScriptedRunner, root: Option<&RootDirectory>) -> BuildOutcome {
    build_full(source, runner, &BTreeMap::new(), (root, ReleaseCommand::First))
}

fn build_with(
    source: &FixtureSource,
    runner: &ScriptedRunner,
    env: &BTreeMap<String, String>,
) -> BuildOutcome {
    build_full(source, runner, env, (None, ReleaseCommand::First))
}

/// A build of `source`, in `root`, whose release command is to run or ran already (`release`).
fn build_full(
    source: &dyn Source,
    runner: &ScriptedRunner,
    env: &BTreeMap<String, String>,
    (root, release): (Option<&RootDirectory>, ReleaseCommand),
) -> BuildOutcome {
    let dir = TempDir::new("server-build");
    let repo = RepoRef::parse(if root.is_some() { "acme/monorepo" } else { "acme/shop" }).unwrap();
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        token: None,
        workdir: dir.path(),
        root,
        timeout: Duration::from_secs(60),
        env,
        log: Some(Path::new(LOG)),
        pushed: false,
        production: true,
        release,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment::default(),
    };
    run_build(
        &request,
        &BuildTools {
            source,
            runner,
            release: runner,
            open: &open,
            configs: &CONFIGS,
            detector: &PackageJson,
            images: None,
            cache: None,
            toolchains: None,
            say: &|_| {},
            hooks: None,
            systems: None,
        },
    )
}

/// A folder uploaded to deploy (decision 0096): its files, and no commit.
struct Folder;

impl Source for Folder {
    fn fetch(
        &self,
        _: &RepoRef,
        _: &str,
        _: Option<&str>,
        _: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        let config = r#"{"buildCommand": "npm run build"}"#;
        std::fs::write(into.join("vercel.json"), config).map_err(|e| SourceError::Failed(e.to_string()))?;
        Ok(Fetched::commit(""))
    }
}

#[test]
fn builds_a_folder_that_has_no_commit_and_reports_none() {
    let runner = ScriptedRunner::default();
    let outcome = build_full(&Folder, &runner, &BTreeMap::new(), (None, ReleaseCommand::First));
    assert_eq!((outcome.result, outcome.commit), (Ok(()), None));
    assert_eq!(runner.ran(), ["npm run build"]);
}

#[test]
fn logs_every_command_of_a_build_in_one_place() {
    let config = r#"{"installCommand": "npm ci", "buildCommand": "npm run build"}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let runner = ScriptedRunner::default();
    assert_eq!(build(&source, &runner).result, Ok(()));
    assert_eq!(runner.ran(), ["npm ci", "npm run build"]);
    assert_eq!(runner.outputs(), [Some(LOG.into()), Some(LOG.into())]);
}

#[test]
fn says_a_time_limit_has_no_function_to_hold_when_the_app_runs_as_a_process() {
    let config = r#"{"buildCommand": "make", "functions": {"api/*.js": {"maxDuration": 30}}}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let outcome = build(&source, &ScriptedRunner::default());
    assert_eq!(outcome.result, Ok(()));
    let warnings = outcome.spec.unwrap().warnings;
    let said: Vec<(&str, &str)> = warnings.iter().map(|w| (w.key.as_str(), w.message.as_str())).collect();
    let why = "applies to the functions a build leaves in .vercel/output; this app runs as a process, with no \
               time limit per request";
    assert_eq!(said, [("functions", why)]);
}

#[test]
fn gives_the_build_the_projects_variables_over_the_config_files() {
    let config = r#"{"buildCommand": "make", "build": {"env": {"API_URL": "from-config", "MODE": "ci"}}}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let runner = ScriptedRunner::default();
    let env: BTreeMap<String, String> = [("API_URL", "from-project"), ("SECRET", "s")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    assert_eq!(build_with(&source, &runner, &env).result, Ok(()));
    let seen: BTreeMap<String, String> = runner.env().remove(0).into_iter().collect();
    assert_eq!(seen["API_URL"], "from-project");
    assert_eq!((seen["MODE"].as_str(), seen["SECRET"].as_str()), ("ci", "s"));
}

#[test]
fn runs_the_install_and_build_commands_the_repository_asks_for() {
    let source = FixtureSource::new(
        "acme/shop",
        &[("vercel.json", r#"{"installCommand": "pnpm i", "buildCommand": "pnpm build"}"#)],
    );
    let runner = ScriptedRunner::default();
    let outcome = build(&source, &runner);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(runner.ran(), ["pnpm i", "pnpm build"]);
    assert_eq!(outcome.spec.map(|s| s.source), Some(ConfigKind::Vercel));
}

#[test]
fn reports_a_failing_build_with_the_end_of_its_output() {
    let source = FixtureSource::new("acme/shop", &[("vercel.json", r#"{"buildCommand": "npm run build"}"#)]);
    let runner = ScriptedRunner::default();
    runner.fail_when("npm run build", "> next build\nError: Cannot find module 'react'");
    let reason = build(&source, &runner).result.unwrap_err();
    assert_eq!(reason, "`npm run build` exited with 1:\n> next build\nError: Cannot find module 'react'");
}

#[test]
fn stops_at_the_first_failing_command() {
    let source = FixtureSource::new(
        "acme/shop",
        &[("vercel.json", r#"{"installCommand": "npm ci", "buildCommand": "npm run build"}"#)],
    );
    let runner = ScriptedRunner::default();
    runner.fail_when("npm ci", "npm ERR! lockfile out of date");
    assert!(build(&source, &runner).result.is_err());
    assert_eq!(runner.ran(), ["npm ci"]);
}

#[test]
fn says_when_the_code_cannot_be_fetched() {
    let runner = ScriptedRunner::default();
    let outcome = build(&FixtureSource::new("acme/elsewhere", &[]), &runner);
    assert_eq!(
        outcome.result,
        Err("acme/shop at main was not found: check the branch, and that Weft's GitHub App reads it if it is private (`weft github repos`)".to_owned())
    );
    assert!(runner.ran().is_empty());
}

#[test]
fn stops_on_a_broken_config_and_names_the_file() {
    let source = FixtureSource::new("acme/shop", &[("vercel.json", "{ not json")]);
    let reason = build(&source, &ScriptedRunner::default()).result.unwrap_err();
    assert!(reason.starts_with("vercel.json: is not valid JSON"), "{reason}");
}

#[test]
fn installs_and_builds_a_repository_with_only_a_package_json() {
    let package = r#"{"scripts": {"build": "astro build"}, "devDependencies": {"astro": "5"}}"#;
    let source = FixtureSource::new("acme/shop", &[("package.json", package)]);
    let runner = ScriptedRunner::default();
    let outcome = build(&source, &runner);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(runner.ran(), ["npm install", "npm run build"]);
    let spec = outcome.spec.unwrap();
    assert_eq!((spec.source, spec.build.output_directory), (ConfigKind::Detected, Some("dist".into())));
}

#[test]
fn builds_nothing_for_a_repository_with_nothing_to_detect() {
    let source = FixtureSource::new("acme/shop", &[("index.html", "<h1>hi</h1>")]);
    let runner = ScriptedRunner::default();
    let outcome = build(&source, &runner);
    assert_eq!(
        outcome,
        BuildOutcome {
            result: Ok(()),
            spec: Some(DeploySpec::empty(ConfigKind::Detected)),
            commit: Some(format!("{:040x}", 1)),
            note: None,
            skipped: None,
        }
    );
    assert!(runner.ran().is_empty());
}

#[test]
fn reads_the_config_and_runs_the_commands_in_the_projects_root_directory() {
    let source = FixtureSource::new(
        "acme/monorepo",
        &[
            ("vercel.json", r#"{"buildCommand": "wrong: the repository's root"}"#),
            ("web/site/vercel.json", r#"{"buildCommand": "make site"}"#),
        ],
    );
    let runner = ScriptedRunner::default();
    let root = RootDirectory::parse("web/site").unwrap();
    let outcome = build_in(&source, &runner, root.as_ref());
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(runner.ran(), ["make site"]);
    assert!(runner.dirs().iter().all(|dir| dir.ends_with("web/site")), "{:?}", runner.dirs());
    assert_eq!(outcome.spec.unwrap().build.root_directory.as_deref(), Some("web/site"));
}

/// As Vercel's builds: the build and release commands find the programs the dependencies installed, in the app's
/// folder and up to the top of the workspace it is in, nearest first; the install, which puts them there, runs with the
/// toolchain's alone, so a `pnpm` a dependency installed never stands in for the build's own.
#[test]
fn the_build_and_release_commands_find_the_dependencies_programs_and_the_install_does_not() {
    let config = r#"{"installCommand": "pnpm install", "buildCommand": "storybook build"}"#;
    let source = FixtureSource::new("acme/monorepo", &[("web/site/vercel.json", config)]);
    let runner = ScriptedRunner::default();
    let root = RootDirectory::parse("web/site").unwrap();
    assert_eq!(build_in(&source, &runner, root.as_ref()).result, Ok(()));
    assert_eq!(runner.ran(), ["pnpm install", "storybook build"]);
    let site = &runner.dirs()[1];
    let top = site.parent().and_then(Path::parent).unwrap();
    let expected =
        [site.as_path(), site.parent().unwrap(), top].map(|folder| folder.join("node_modules/.bin"));
    assert_eq!(runner.programs(), [Vec::new(), expected.to_vec()], "none for the install, then the build's");

    let procfile = "web: node server.js\nrelease: prisma migrate deploy\n";
    let source = FixtureSource::new("acme/shop", &[("Procfile", procfile), ("package.json", "{}")]);
    let runner = ScriptedRunner::default();
    assert_eq!(build(&source, &runner).result, Ok(()));
    let ran = runner.ran();
    let release = ran.iter().position(|command| command == "prisma migrate deploy").unwrap();
    assert_eq!(runner.programs()[release], [runner.dirs()[release].join("node_modules/.bin")]);
}

#[test]
fn fails_when_the_root_directory_is_not_in_the_repository() {
    let source = FixtureSource::new("acme/monorepo", &[("README.md", "hi")]);
    let root = RootDirectory::parse("web/site").unwrap();
    let outcome = build_in(&source, &ScriptedRunner::default(), root.as_ref());
    assert_eq!(
        outcome.result,
        Err("the root directory web/site is not in the repository on main".to_owned())
    );
}

#[test]
fn fails_naming_a_root_directory_nobody_can_read_before_anything_is_fetched() {
    let root = RootDirectory::unreadable(".. ");
    // Nothing answers for this source, so a fetch says so in place of the reason.
    let source = FixtureSource::new("acme/other", &[]);
    let why = build_in(&source, &ScriptedRunner::default(), Some(&root)).result.unwrap_err();
    assert!(why.starts_with("the project's root directory (cannot be read: ..) "), "{why}");
}

#[test]
fn serves_what_the_build_left_in_vercel_output_in_place_of_its_config() {
    let config = r#"{"buildCommand": "vite build", "crons": [{"path": "/api/tick", "schedule": "0 * * * *"}],
        "redirects": [{"source": "/a", "destination": "/b"}],
        "functions": {"fn.js": {"maxDuration": 30}, "lib/*.go": {"maxDuration": 5}}}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let output = r#"{"version": 3, "routes": [{"handle": "filesystem"}, {"src": "/.*", "dest": "/fn"}]}"#;
    let opened = std::cell::Cell::new(0);
    // The checkout, before the build and after it: the build wrote `.vercel/output`.
    let open = |_: &Path| -> Box<dyn RepoFiles> {
        opened.set(opened.get() + 1);
        let mut files = vec![("vercel.json", config)];
        if opened.get() > 1 {
            files.extend([
                (".vercel/output/config.json", output),
                (".vercel/output/functions/fn.func/.vc-config.json", r#"{"runtime": "nodejs22.x"}"#),
            ]);
        }
        Box::new(MemoryFiles::new(&files))
    };
    let configs: [&dyn ConfigSource; 2] = [&BuildOutputApi, &VercelJson];
    let dir = TempDir::new("server-build");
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
        configs: &configs,
        detector: &PackageJson,
        images: None,
        cache: None,
        toolchains: None,
        say: &|_| {},
        hooks: None,
        systems: None,
    };
    let outcome = run_build(&request, &tools);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(runner.ran(), ["vite build"]);
    let spec = outcome.spec.unwrap();
    assert_eq!(spec.source, ConfigKind::BuildOutput);
    let output = spec.output.clone().unwrap();
    assert_eq!(output.functions, ["fn"]);
    assert_eq!(output.time_limits.get("fn"), Some(&30), "vercel.json's maxDuration is its time limit");
    assert_eq!(spec.build.build_command.as_deref(), Some("vite build"), "what ran is kept");
    assert_eq!(spec.crons.len(), 1, "vercel.json's crons still run");
    let warned: Vec<&str> = spec.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(warned, ["redirects", "functions.lib/*.go"]);
}

#[path = "server_build_api_tests.rs"]
mod api;
#[path = "server_build_cache_tests.rs"]
mod cache;
#[path = "server_build_hook_tests.rs"]
mod hook;
#[path = "server_build_image_tests.rs"]
mod image;
#[path = "server_build_related_tests.rs"]
mod related;
#[path = "server_build_release_tests.rs"]
mod release;
#[path = "server_build_runtime_tests.rs"]
mod runtime;
#[path = "server_build_skip_tests.rs"]
mod skip;
#[path = "server_build_system_tests.rs"]
mod system;
#[path = "server_build_within_tests.rs"]
mod within;
