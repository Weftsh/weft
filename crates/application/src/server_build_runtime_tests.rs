//! The runtime a build runs on (decision 0090): what the repository asks for, provided by the server, said in the
//! build's log, handed to every command and recorded with the build.

use std::cell::RefCell;

use weft_adapter_config_vercel::VercelJson;
use weft_adapter_fakes::{FixtureSource, MemoryFiles, MemoryToolchains, ScriptedRunner};
use weft_adapter_frameworks::PackageJson;
use weft_domain::{ManagerTool, ManagerVersion, Version};
use weft_testkit::TempDir;
use weft_testkit::toolchains::Published;

use super::*;

const ROOT: &str = "/var/lib/weft/toolchains";

/// Reads every file of the checkout, as the agent does.
fn open(dir: &Path) -> Box<dyn RepoFiles> {
    let (mut files, mut folders) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let name = path.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                files.push((name, text));
            }
        }
    }
    let pairs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    Box::new(MemoryFiles::new(&pairs))
}

pub(super) fn toolchains() -> MemoryToolchains {
    let published = Published::usual();
    MemoryToolchains::new(ROOT.into(), published.node, published.managers)
}

/// Builds `files` with `toolchains`, as a rebuild of one that ran on `ran` when it is given: how it went, what each
/// command was handed, and the lines it added to its log.
pub(super) fn build(
    files: &[(&str, &str)],
    toolchains: &MemoryToolchains,
    ran: Option<&Toolchain>,
) -> (BuildOutcome, Vec<Vec<PathBuf>>, Vec<String>) {
    build_with(files, toolchains, ran, &BTreeMap::new())
}

/// The same, with the project's variables `env`.
pub(super) fn build_with(
    files: &[(&str, &str)],
    toolchains: &MemoryToolchains,
    ran: Option<&Toolchain>,
    env: &BTreeMap<String, String>,
) -> (BuildOutcome, Vec<Vec<PathBuf>>, Vec<String>) {
    let source = FixtureSource::new("acme/shop", files);
    let runner = ScriptedRunner::default();
    let dir = TempDir::new("runtime-build");
    let repo = RepoRef::parse("acme/shop").unwrap();
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        token: None,
        workdir: dir.path(),
        root: None,
        timeout: Duration::from_secs(60),
        env,
        log: None,
        pushed: false,
        production: true,
        release: ReleaseCommand::First,
        image: "localhost/weft-prj_shop",
        toolchain: ran,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment::default(),
    };
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_owned());
    let configs: [&dyn ConfigSource; 1] = [&VercelJson];
    let tools = BuildTools {
        source: &source,
        runner: &runner,
        release: &runner,
        open: &open,
        configs: &configs,
        detector: &PackageJson,
        images: None,
        cache: None,
        toolchains: Some(toolchains),
        say: &say,
        hooks: None,
        systems: None,
    };
    let outcome = run_build(&request, &tools);
    // Progress markers are held by their own test; other cases assert the human lines alone.
    (outcome, runner.toolchains(), without_progress(said.into_inner()))
}

/// Drop `weft:progress` timeline markers (decision 0224) so assertions stay about what was said of the build.
pub(super) fn without_progress(said: Vec<String>) -> Vec<String> {
    said.into_iter().filter(|line| !line.starts_with("weft:progress ")).collect()
}

pub(super) fn folder(tool: &str, version: &str) -> PathBuf {
    Path::new(ROOT).join(tool).join(version)
}

const PNPM_ON_20: &str = r#"{"engines": {"node": "20.x"}, "packageManager": "pnpm@9.15.0",
    "scripts": {"build": "vite build"}}"#;

#[test]
fn builds_on_the_runtime_the_repository_asks_for_and_says_where_it_came_from() {
    let toolchains = toolchains();
    let (outcome, handed, said) = build(&[("package.json", PNPM_ON_20)], &toolchains, None);
    assert_eq!(outcome.result, Ok(()));
    let ran = outcome.spec.unwrap().build.toolchain.unwrap();
    assert_eq!(ran.to_string(), "Node 20.18.1 with pnpm 9.15.0");
    assert_eq!(
        said,
        ["Node 20.18.1, fetched from nodejs.org", "pnpm 9.15.0, fetched from registry.npmjs.org"]
    );
    let both = vec![folder("pnpm", "9.15.0"), folder("node", "20.18.1")];
    assert_eq!(handed, [both.clone(), both], "the install and the build both run on it");
    let (_, _, again) = build(&[("package.json", PNPM_ON_20)], &toolchains, None);
    assert_eq!(again, ["Node 20.18.1, kept on this server", "pnpm 9.15.0, kept on this server"]);
}

#[test]
fn a_rebuild_runs_on_exactly_the_runtime_its_first_build_ran_on() {
    let ran = Toolchain {
        node: Version::new(20, 18, 1),
        manager: Some(ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 14, 4) }),
        bun: None,
        program: None,
    };
    let asks_latest = r#"{"packageManager": "pnpm", "scripts": {"build": "vite build"}}"#;
    let (outcome, handed, _) = build(&[("package.json", asks_latest)], &toolchains(), Some(&ran));
    assert_eq!(outcome.spec.unwrap().build.toolchain, Some(ran));
    assert_eq!(handed.first().unwrap(), &[folder("pnpm", "9.14.4"), folder("node", "20.18.1")]);
}

#[test]
fn fails_the_build_saying_so_when_no_release_matches_and_runs_nothing() {
    let asks = r#"{"engines": {"node": "15.99"}, "scripts": {"build": "vite build"}}"#;
    let (outcome, handed, _) = build(&[("package.json", asks)], &toolchains(), None);
    assert_eq!(outcome.result, Err("No Node release matches 15.99 (engines.node)".to_owned()));
    assert!(handed.is_empty(), "{handed:?}");
}

#[test]
fn refuses_a_download_that_does_not_match_its_published_sum() {
    let tampered = toolchains().tampered(Version::new(22, 11, 0));
    let asks = r#"{"scripts": {"build": "vite build"}}"#;
    let (outcome, _, _) = build(&[("package.json", asks)], &tampered, None);
    let why = outcome.result.unwrap_err();
    assert!(
        why.starts_with("node-v22.11.0-linux-") && why.ends_with("does not match SHASUMS256.txt"),
        "{why}"
    );
    assert!(tampered.kept().is_empty());
}

#[test]
fn gives_no_runtime_to_a_repository_with_no_package_json() {
    let toolchains = toolchains();
    let (outcome, handed, said) = build(&[("vercel.json", r#"{"buildCommand": "make"}"#)], &toolchains, None);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(outcome.spec.unwrap().build.toolchain, None);
    assert_eq!((handed, said), (vec![Vec::new()], Vec::<String>::new()));
    assert!(toolchains.kept().is_empty());
}

#[test]
fn emits_progress_markers_for_clone_and_build() {
    let package = r#"{"scripts": {"build": "vite build"}}"#;
    let source = FixtureSource::new("acme/shop", &[("package.json", package)]);
    let runner = ScriptedRunner::default();
    let dir = TempDir::new("progress-build");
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
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_owned());
    let configs: [&dyn ConfigSource; 1] = [&VercelJson];
    let tools = BuildTools {
        source: &source,
        runner: &runner,
        release: &runner,
        open: &open,
        configs: &configs,
        detector: &PackageJson,
        images: None,
        cache: None,
        toolchains: Some(&toolchains()),
        say: &say,
        hooks: None,
        systems: None,
    };
    assert_eq!(run_build(&request, &tools).result, Ok(()));
    let said = said.into_inner();
    assert!(said.iter().any(|line| line == "weft:progress step=clone"), "{said:?}");
    assert!(said.iter().any(|line| line == "weft:progress step=clone done"), "{said:?}");
    assert!(said.iter().any(|line| line == "weft:progress step=build"), "{said:?}");
    assert!(said.iter().any(|line| line == "weft:progress step=build done"), "{said:?}");
}

#[path = "server_build_program_tests.rs"]
mod program;
