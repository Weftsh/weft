//! A build's cache (decisions 0079 and 0155): every command's home, and a framework's caches put back and kept.

use std::cell::RefCell;

use weft_adapter_fakes::{FixtureSource, MemoryBuildCache, MemoryFiles, ScriptedRunner};
use weft_adapter_frameworks::PackageJson;
use weft_domain::RootDirectory;
use weft_ports::BuildCacheError;
use weft_testkit::TempDir;

use super::*;

const NEXT_APP: &str =
    r#"{"dependencies":{"next":"15"},"scripts":{"build":"next build","start":"next start"}}"#;

const GATSBY_SITE: &str = r#"{"dependencies":{"gatsby":"3"},"scripts":{"build":"gatsby build"}}"#;

/// The project's folder as it is: every file in it, by its path inside it.
fn open(dir: &Path) -> Box<dyn RepoFiles> {
    fn walk(dir: &Path, at: &str, files: &mut Vec<(String, String)>) {
        for item in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let path = if at.is_empty() { name } else { format!("{at}/{name}") };
            if item.path().is_dir() {
                walk(&item.path(), &path, files);
            } else {
                files.push((path, std::fs::read_to_string(item.path()).unwrap_or_default()));
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, "", &mut files);
    let files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect();
    Box::new(MemoryFiles::new(&files))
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
        release: ReleaseCommand::First,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment::default(),
    };
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_owned());
    let tools = BuildTools {
        source,
        runner,
        release: runner,
        open: &open,
        configs: &[],
        detector: &PackageJson,
        images: None,
        cache: Some(cache),
        toolchains: None,
        say: &say,
        hooks: None,
        systems: None,
    };
    let outcome = run_build(&request, &tools);
    (outcome, super::runtime::without_progress(said.into_inner()))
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
fn puts_back_gatsbys_cache_and_public_folder_together_and_keeps_both() {
    let (cache, _dir) = cache();
    let source = FixtureSource::new("acme/shop", &[("package.json", GATSBY_SITE)]);
    let first = ScriptedRunner::default();
    first.writes_when("run build", ".cache/redux/pages", "the first build's pages");
    first.writes_when("run build", "public/index.html", "the first build's page");
    let (outcome, _) = build(&source, &first, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    let second = ScriptedRunner::default();
    second.writes_when("run build", "public/about/index.html", "the second build's page");
    let (outcome, said) = build(&source, &second, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(
        said,
        ["put .cache back as the last build kept it", "put public back as the last build kept it"]
    );
    assert_eq!(kept(&cache, ".cache", "redux/pages").as_deref(), Some("the first build's pages"));
    assert_eq!(kept(&cache, "public", "index.html").as_deref(), Some("the first build's page"));
    assert_eq!(kept(&cache, "public", "about/index.html").as_deref(), Some("the second build's page"));
}

#[test]
fn builds_what_the_commit_holds_and_keeps_nothing_when_it_holds_one_of_the_cache_folders() {
    let (cache, _dir) = cache();
    let first = ScriptedRunner::default();
    first.writes_when("run build", ".cache/redux/pages", "the first build's pages");
    first.writes_when("run build", "public/index.html", "the first build's page");
    let source = FixtureSource::new("acme/shop", &[("package.json", GATSBY_SITE)]);
    assert_eq!(build(&source, &first, &cache, None).0.result, Ok(()));
    let committed = FixtureSource::new(
        "acme/shop",
        &[("package.json", GATSBY_SITE), ("public/robots.txt", "User-agent: *")],
    );
    let second = ScriptedRunner::default();
    second.writes_when("run build", ".cache/redux/pages", "the second build's pages");
    let (outcome, said) = build(&committed, &second, &cache, None);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(said, ["the commit holds public, so its framework's caches are neither put back nor kept"]);
    assert_eq!(kept(&cache, ".cache", "redux/pages").as_deref(), Some("the first build's pages"));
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
