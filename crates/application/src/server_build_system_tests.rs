//! A Jekyll or Middleman site built on the system its preset names (decision 0158), through `run_build`: the system
//! prepared and said in the build's log, every command run on it with its variables, the build and release commands
//! finding what its tools installed in the project, and a build failing, saying why, where it cannot be had.

use std::cell::{Cell, RefCell};

use weft_adapter_fakes::{FixtureSource, MemoryFiles, ScriptedRunner};
use weft_domain::{BuildSettings, BuildSystem, ImageConfig, Preset};
use weft_ports::{ConfigError, FrameworkDetector};
use weft_testkit::TempDir;

use crate::build_system::{PrepareSystem, PreparedSystem};

use super::*;

const ROOT: &str = "/var/lib/weft/systems/ruby/rootfs";

/// Detects every project as a site whose preset builds on `system`, as the frameworks adapter detects Jekyll's.
struct Site {
    system: Option<BuildSystem>,
}

impl FrameworkDetector for Site {
    fn detect(&self, _: &dyn RepoFiles, _: Option<&str>) -> Result<Option<Preset>, ConfigError> {
        let build = BuildSettings {
            framework: Some("jekyll".to_owned()),
            install_command: Some("bundle install".to_owned()),
            build_command: Some("jekyll build".to_owned()),
            output_directory: Some("_site".into()),
            system: self.system,
            ..BuildSettings::default()
        };
        Ok(Some(Preset { build, services: Vec::new(), warnings: Vec::new() }))
    }
}

/// Ruby's system as the agent prepares it: its image's variables as Ruby's official image has them.
fn prepared(pulled: bool) -> PreparedSystem {
    let env = [
        ("PATH", "/usr/local/bundle/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
        ("LANG", "C.UTF-8"),
        ("RUBY_VERSION", "3.3.14"),
        ("GEM_HOME", "/usr/local/bundle"),
        ("BUNDLE_APP_CONFIG", "/usr/local/bundle"),
    ];
    let env = env.map(|(name, value)| (name.to_owned(), value.to_owned())).to_vec();
    PreparedSystem {
        root: ROOT.into(),
        image: ImageConfig { env, ..ImageConfig::default() },
        from: "docker.io/library/ruby:3.3.14-bookworm".to_owned(),
        pulled,
    }
}

/// Builds a site whose preset names `system` with the project's variables `env`, on a server whose agent prepares
/// systems with `systems`: how it went, what the runner was handed, the lines it added to its log, and the checkout.
fn build(
    system: Option<BuildSystem>,
    systems: Option<&PrepareSystem<'_>>,
    env: &BTreeMap<String, String>,
) -> (BuildOutcome, ScriptedRunner, Vec<String>, TempDir) {
    let files = [("_config.yml", "title: Notes\n"), ("Gemfile", "gem \"jekyll\"\n")];
    let source = FixtureSource::new("acme/notes", &files);
    let open = |_: &Path| -> Box<dyn RepoFiles> { Box::new(MemoryFiles::new(&files)) };
    let runner = ScriptedRunner::default();
    let dir = TempDir::new("server-build-system");
    let repo = RepoRef::parse("acme/notes").unwrap();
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
        image: "localhost/weft-prj_notes",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment::default(),
    };
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_owned());
    let tools = BuildTools {
        source: &source,
        runner: &runner,
        release: &runner,
        open: &open,
        configs: &[],
        detector: &Site { system },
        images: None,
        cache: None,
        toolchains: None,
        say: &say,
        hooks: None,
        systems,
    };
    let outcome = run_build(&request, &tools);
    (outcome, runner, said.into_inner(), dir)
}

fn get<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    env.iter().find(|(given, _)| given == name).map(|(_, value)| value.as_str())
}

#[test]
fn runs_every_command_on_the_system_its_preset_names_with_the_systems_variables() {
    let asked = Cell::new(0);
    let systems = |system: BuildSystem| {
        asked.set(asked.get() + 1);
        assert_eq!(system, BuildSystem::Ruby);
        Ok(prepared(true))
    };
    let env = BTreeMap::from([("BUNDLE_RETRY".to_owned(), "1".to_owned())]);
    let (outcome, runner, said, dir) = build(Some(BuildSystem::Ruby), Some(&systems), &env);
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(asked.get(), 1);
    assert_eq!(runner.ran(), ["bundle install", "jekyll build"]);
    assert_eq!(runner.systems(), [Some(PathBuf::from(ROOT)), Some(PathBuf::from(ROOT))]);
    assert!(
        said.contains(&"Ruby's system, docker.io/library/ruby:3.3.14-bookworm, pulled".to_owned()),
        "{said:?}"
    );
    let checkout = dir.path();
    for env in runner.env() {
        // The image's own, but not its `PATH`, which the runner makes; the system's settings over the image's, where
        // the install keeps the gems; the project's own over both.
        assert_eq!(get(&env, "LANG"), Some("C.UTF-8"));
        assert_eq!(get(&env, "RUBY_VERSION"), Some("3.3.14"));
        assert_eq!(get(&env, "PATH"), None);
        let gems = checkout.join("vendor/bundle/ruby/3.3.0").display().to_string();
        assert_eq!(get(&env, "GEM_HOME"), Some(gems.as_str()));
        let own = checkout.join(".bundle").display().to_string();
        assert_eq!(get(&env, "BUNDLE_APP_CONFIG"), Some(own.as_str()));
        assert_eq!(get(&env, "BUNDLE_PATH"), Some("vendor/bundle"));
        assert_eq!(get(&env, "BUNDLE_RETRY"), Some("1"));
        assert_eq!(get(&env, "VERCEL"), Some("1"));
    }
    let installed = [checkout.join("vendor/bin"), checkout.join("vendor/bundle/ruby/3.3.0/bin")];
    let programs = runner.programs();
    assert_eq!(programs.first(), Some(&Vec::new()), "the install finds nothing it has yet to install");
    let build = programs.get(1).unwrap();
    assert_eq!(build.first(), Some(&checkout.join("node_modules/.bin")));
    assert!(build.ends_with(&installed), "{build:?}");
}

#[test]
fn says_a_system_kept_on_the_server_from_an_earlier_build() {
    let systems = |_: BuildSystem| Ok(prepared(false));
    let (outcome, _, said, _dir) = build(Some(BuildSystem::Ruby), Some(&systems), &BTreeMap::new());
    assert_eq!(outcome.result, Ok(()));
    let line = "Ruby's system, docker.io/library/ruby:3.3.14-bookworm, kept on this server".to_owned();
    assert!(said.contains(&line), "{said:?}");
}

#[test]
fn fails_a_build_whose_system_this_server_cannot_provide_and_runs_nothing() {
    let (outcome, runner, _, _dir) = build(Some(BuildSystem::Ruby), None, &BTreeMap::new());
    let reason = "this site builds on Ruby's system, which this server cannot provide";
    assert_eq!(outcome.result, Err(reason.to_owned()));
    assert_eq!(outcome.spec.and_then(|spec| spec.build.system), Some(BuildSystem::Ruby));
    assert!(runner.ran().is_empty());
}

#[test]
fn fails_a_build_whose_system_could_not_be_had_saying_why() {
    let systems = |_: BuildSystem| Err("buildah said: pull refused".to_owned());
    let (outcome, runner, _, _dir) = build(Some(BuildSystem::Ruby), Some(&systems), &BTreeMap::new());
    assert_eq!(outcome.result, Err("Ruby's system could not be had: buildah said: pull refused".to_owned()));
    assert!(runner.ran().is_empty());
}

#[test]
fn builds_a_site_whose_preset_names_no_system_on_the_servers_own() {
    let systems = |_: BuildSystem| -> Result<PreparedSystem, String> { panic!("no system was asked for") };
    let (outcome, runner, said, _dir) = build(None, Some(&systems), &BTreeMap::new());
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(runner.systems(), [None, None]);
    assert!(runner.env().iter().all(|env| get(env, "BUNDLE_PATH").is_none()));
    assert!(!said.iter().any(|line| line.contains("system")), "{said:?}");
}
