use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::Duration;

use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_config_vercel::{BuildOutputApi, VercelJson};
use weft_adapter_fakes::MemoryFiles;
use weft_adapter_frameworks::PackageJson;
use weft_adapter_fs::FsRepo;
use weft_domain::{BuildSetting, ProjectBuild, RepoRef, RepoToken, RootDirectory};
use weft_ports::{
    CommandError, CommandOutcome, CommandRunner, CommandSpec, ConfigError, ConfigSource, Fetched, Source,
    SourceError,
};
use weft_testkit::TempDir;

use crate::ReleaseCommand;
use crate::deploy_config::resolve_deploy;
use crate::server_build::{BuildOutcome, BuildRequest, BuildTools, run_build};

/// What a clone, or a build command, leaves in the checkout.
struct Leaves<F>(F);

impl<F: Fn(&Path)> Source for Leaves<F> {
    fn fetch(
        &self,
        _: &RepoRef,
        _: &str,
        _: Option<&str>,
        _: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        (self.0)(into);
        Ok(Fetched::commit("0123abcd"))
    }
}

impl<F: Fn(&Path)> CommandRunner for Leaves<F> {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        (self.0)(spec.checkout);
        Ok(CommandOutcome {
            succeeded: true,
            exit_code: Some(0),
            timed_out: false,
            output_tail: String::new(),
        })
    }
}

/// Builds what `clones` leaves in a checkout, its one command leaving what `builds` does, read from disk as the agent
/// reads it. Beside the checkout, `private` is a folder that is not the repository's.
fn built(root: Option<&str>, clones: impl Fn(&Path), builds: impl Fn(&Path)) -> BuildOutcome {
    let dir = TempDir::new("build-place");
    std::fs::create_dir(dir.path().join("private")).unwrap();
    std::fs::write(dir.path().join("private/index.html"), "not the repository's").unwrap();
    let workdir = dir.path().join("checkout");
    std::fs::create_dir(&workdir).unwrap();
    let (repo, root) = (RepoRef::parse("acme/shop").unwrap(), root.map(root_directory));
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        token: None,
        workdir: &workdir,
        root: root.as_ref(),
        timeout: Duration::from_secs(60),
        env: &BTreeMap::new(),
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
    let configs: [&dyn ConfigSource; 2] = [&BuildOutputApi, &VercelJson];
    let tools = BuildTools {
        source: &Leaves(clones),
        runner: &Leaves(builds),
        release: &weft_adapter_fakes::ScriptedRunner::default(),
        open: &|dir| Box::new(FsRepo::within(&workdir, dir)),
        configs: &configs,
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

fn root_directory(path: &str) -> RootDirectory {
    RootDirectory::parse(path).unwrap().unwrap()
}

/// A site in `folder` whose build leaves it in `out`.
fn site(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    let config = r#"{"buildCommand": "make", "outputDirectory": "out"}"#;
    std::fs::write(folder.join("vercel.json"), config).unwrap();
}

const LEADS_OUT: &str = "a link that leads out of the repository";

#[test]
fn builds_nothing_in_a_root_directory_that_is_a_link_out_of_the_repository() {
    let outcome = built(
        Some("site"),
        |checkout| symlink("../private", checkout.join("site")).unwrap(),
        |_| panic!("a command ran in it"),
    );
    let why = outcome.result.unwrap_err();
    assert!(why.starts_with(&format!("the root directory site is {LEADS_OUT}")), "{why}");
}

#[test]
fn serves_nothing_from_an_output_directory_its_build_left_as_a_link_out_of_the_repository() {
    let leaves_out = |checkout: &Path| symlink("../private", checkout.join("out")).unwrap();
    let why = built(None, site, leaves_out).result.unwrap_err();
    assert!(why.starts_with(&format!("the output directory out is {LEADS_OUT}")), "{why}");
}

#[test]
fn serves_nothing_from_a_root_directory_its_build_swapped_for_a_link_out_of_the_repository() {
    let swaps = |checkout: &Path| {
        std::fs::rename(checkout.join("site"), checkout.join("was")).unwrap();
        symlink("../private", checkout.join("site")).unwrap();
    };
    let why = built(Some("site"), |checkout| site(&checkout.join("site")), swaps).result.unwrap_err();
    assert!(why.starts_with(&format!("the root directory site is {LEADS_OUT}")), "{why}");
}

/// A monorepo may name its site by a link, and a build may leave its newest output as one (`out -> dist`).
#[test]
fn follows_a_link_that_stays_in_the_repository() {
    let clones = |checkout: &Path| {
        site(&checkout.join("packages/site"));
        symlink("packages/site", checkout.join("site")).unwrap();
    };
    let builds = |checkout: &Path| {
        let site = checkout.join("packages/site");
        std::fs::create_dir(site.join("dist")).unwrap();
        symlink("dist", site.join("out")).unwrap();
    };
    let outcome = built(Some("site"), clones, builds);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(outcome.spec.unwrap().build.output_directory, Some("out".into()));
}

/// The agent reads these outside a build's memory limit, so it reads no more than 32 MB of one: a build that leaves a
/// larger one fails with its name, never with the agent out of memory, and never as if the file were not there.
#[test]
fn says_which_file_is_too_large_to_read() {
    let large = |path: &Path| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(path).unwrap().set_len(weft_ports::LARGEST_REPO_FILE + 1).unwrap();
    };
    let committed = built(None, |checkout| large(&checkout.join("vercel.json")), |_| {});
    let left = built(None, site, |checkout| large(&checkout.join(".vercel/output/config.json")));
    for (outcome, file) in [(committed, "vercel.json"), (left, ".vercel/output/config.json")] {
        let why = outcome.result.unwrap_err();
        assert_eq!(why, format!("{file}: larger than 32 MB, more than Weft reads of one file"));
    }
}

/// Its `ignoreCommand` and its build run in the checkout, and may leave any of these a link.
#[test]
fn looks_at_each_place_a_builds_commands_could_have_moved() {
    use weft_adapter_fakes::MemoryFiles;
    use weft_domain::{ConfigKind, DeploySpec};
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.dockerfile = Some("ci/Dockerfile".to_owned());
    spec.build.output_directory = Some("out".into());
    spec.build.root_directory = Some("site".to_owned());
    let files = MemoryFiles::new(&[("index.html", "<h1>")]);
    assert_eq!(super::led_out(&files, &spec), None);
    for (link, what) in [
        ("", "the root directory site"),
        ("ci/Dockerfile", "the Dockerfile ci/Dockerfile"),
        ("out", "the output directory out"),
    ] {
        let why = super::led_out(&files.clone().with_links_out(&[link]), &spec).unwrap();
        assert!(why.starts_with(&format!("{what} is {LEADS_OUT}")), "{why}");
    }
}

/// It was served as a site of the repository's files, with no word of the Dockerfile.
#[test]
fn a_dockerfile_that_is_a_link_out_fails_the_deploy_wherever_it_is() {
    let mut named = ProjectBuild::default();
    named.set(BuildSetting::Dockerfile, "ci_cd/Dockerfile").unwrap();
    for (path, settings) in [("Dockerfile", ProjectBuild::default()), ("ci_cd/Dockerfile", named)] {
        let files = MemoryFiles::new(&[("index.html", "<h1>")]).with_links_out(&[path]);
        let said = resolve_deploy(&[&Dockerfile], &PackageJson, &files, &settings);
        assert_eq!(said.unwrap_err(), ConfigError::leads_out(path));
    }
}
