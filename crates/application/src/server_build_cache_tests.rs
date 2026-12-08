//! A build's cache (decision 0079): every command's home, and Next.js's cache put back and kept.

use std::cell::RefCell;

use weft_adapter_fakes::{FixtureSource, MemoryBuildCache, MemoryFiles, ScriptedRunner};
use weft_adapter_frameworks::PackageJson;
use weft_domain::RootDirectory;
use weft_ports::BuildCacheError;
use weft_testkit::TempDir;

use super::*;

const NEXT_APP: &str =
    r#"{"dependencies":{"next":"15"},"scripts":{"build":"next build","start":"next start"}}"#;

fn open(dir: &Path) -> Box<dyn RepoFiles> {
    let package = std::fs::read_to_string(dir.join("package.json")).unwrap_or_default();
    Box::new(MemoryFiles::new(&[("package.json", package.as_str())]))
}

/// Builds `source`'s last commit with `cache`: how it went, and the lines it added to its log.
fn build(
    source: &FixtureSource,
    runner: &ScriptedRunner,
    cache: &dyn BuildCache,
    root: Option<&RootDirectory>,
) -> (BuildOutcome, Vec<String>) {
    let dir = TempDir::new("cached-build");
    let repo = RepoRef::parse(source_repo(root)).unwrap();
    let env = BTreeMap::new();
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        token: None,
        workdir: dir.path(),
        root,
        timeout: Duration::from_secs(60),
        env: &env,
        log: None,
        pushed: false,
        production: true,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        deployment: crate::Deployment::default(),
    };
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_owned());
    let tools = BuildTools {
        source,
        runner,
        open: &open,
        configs: &[],
        detector: &PackageJson,
        images: None,
        cache: Some(cache),
        toolchains: None,
        say: &say,
        hooks: None,
    };
    let outcome = run_build(&request, &tools);
    (outcome, said.into_inner())
}

fn source_repo(root: Option<&RootDirectory>) -> &'static str {
    if root.is_some() { "acme/monorepo" } else { "acme/shop" }
}

fn kept(cache: &dyn BuildCache, path: &str, file: &str) -> Option<String> {
    let dir = TempDir::new("cache-read");
    cache.restore(dir.path(), path).unwrap();
    std::fs::read_to_string(dir.path().join(path).join(file)).ok()
}

fn cache() -> (MemoryBuildCache, TempDir) {
    let dir = TempDir::new("build-cache-home");
    (MemoryBuildCache::new(dir.path().join("home")), dir)
}

#[test]
fn gives_every_command_the_caches_home() {
    let (cache, _dir) = cache();
    let source = FixtureSource::new("acme/shop", &[("package.json", NEXT_APP)]);
    let runner = ScriptedRunner::default();
    let (outcome, _) = build(&source, &runner, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert!(runner.ran().len() >= 2, "{:?}", runner.ran());
    assert!(runner.homes().iter().all(|home| home.as_deref() == Some(cache.home().as_path())));
}

#[test]
fn puts_next_js_cache_back_before_building_and_keeps_what_the_build_left() {
    let (cache, _dir) = cache();
    let source = FixtureSource::new("acme/shop", &[("package.json", NEXT_APP)]);
    let first = ScriptedRunner::default();
    first.writes_when("run build", ".next/cache/first.txt", "from the first build");
    let (outcome, said) = build(&source, &first, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert!(said.is_empty(), "{said:?}");
    let second = ScriptedRunner::default();
    second.writes_when("run build", ".next/cache/second.txt", "from the second build");
    let (outcome, said) = build(&source, &second, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(said, ["put .next/cache back as the last build kept it"]);
    assert_eq!(kept(&cache, ".next/cache", "first.txt").as_deref(), Some("from the first build"));
    assert_eq!(kept(&cache, ".next/cache", "second.txt").as_deref(), Some("from the second build"));
}

#[test]
fn keeps_nothing_of_a_build_that_failed() {
    let (cache, _dir) = cache();
    let source = FixtureSource::new("acme/shop", &[("package.json", NEXT_APP)]);
    let runner = ScriptedRunner::default();
    runner.writes_when("run build", ".next/cache/half.txt", "half built");
    runner.fail_when("run build", "Type error");
    let (outcome, _) = build(&source, &runner, &cache, None);
    assert!(outcome.result.is_err());
    assert_eq!(kept(&cache, ".next/cache", "half.txt"), None);
}

#[test]
fn keeps_the_cache_inside_the_projects_root_directory() {
    let (cache, _dir) = cache();
    let source = FixtureSource::new("acme/monorepo", &[("apps/web/package.json", NEXT_APP)]);
    let runner = ScriptedRunner::default();
    runner.writes_when("run build", ".next/cache/webpack.pack", "compiled");
    let root = RootDirectory::parse("apps/web").unwrap();
    let (outcome, _) = build(&source, &runner, &cache, root.as_ref());
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(kept(&cache, "apps/web/.next/cache", "webpack.pack").as_deref(), Some("compiled"));
}

#[test]
fn keeps_no_cache_for_a_framework_that_has_none() {
    let (cache, _dir) = cache();
    let vite = r#"{"devDependencies":{"vite":"6"},"scripts":{"build":"vite build"}}"#;
    let source = FixtureSource::new("acme/shop", &[("package.json", vite)]);
    let runner = ScriptedRunner::default();
    runner.writes_when("run build", ".next/cache/stray.txt", "not Next.js");
    let (outcome, said) = build(&source, &runner, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(kept(&cache, ".next/cache", "stray.txt"), None);
}

/// A cache whose folder is a link in the checkout: what it says, and whether it was asked to keep it.
#[derive(Debug, Default)]
struct Linked {
    kept: std::sync::Mutex<bool>,
}

impl BuildCache for Linked {
    fn home(&self) -> std::path::PathBuf {
        std::path::PathBuf::from("/data/cache/prj_shop/production/home")
    }

    fn restore(&self, _checkout: &Path, _path: &str) -> Result<bool, BuildCacheError> {
        Err(BuildCacheError::Link(".next".to_owned()))
    }

    fn keep(&self, _checkout: &Path, _path: &str) -> Result<(), BuildCacheError> {
        *self.kept.lock().unwrap() = true;
        Ok(())
    }
}

#[test]
fn builds_on_without_the_cache_when_a_folder_on_its_way_is_a_link() {
    let cache = Linked::default();
    let source = FixtureSource::new("acme/shop", &[("package.json", NEXT_APP)]);
    let runner = ScriptedRunner::default();
    let (outcome, said) = build(&source, &runner, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(said, [".next is a link in the build, so its cache is neither put back nor kept"]);
    assert!(!*cache.kept.lock().unwrap());
}
