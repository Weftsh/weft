//! `specs/tla/CallerPorts.tla`, of a revision's commands, and which of what a server runs for a project is one.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
use weft_contracts::{AssignedJob, Work};
use weft_domain::ImageConfig;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};
use weft_testkit::TempDir;

use super::super::services_tests::{BOTH, Server, router_beside, table};
use super::*;
use crate::Agent;
use crate::work::Worked;

/// Runs a command by looking at the server while it runs.
struct During<F>(F);

impl<F: Fn(&CommandSpec<'_>)> CommandRunner for During<F> {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        (self.0)(spec);
        Ok(CommandOutcome {
            succeeded: true,
            exit_code: Some(0),
            timed_out: false,
            output_tail: String::new(),
        })
    }
}

/// Runs a command of `rev_1` as its app runs, `during` looking at it.
fn run(server: &Server, production: Option<bool>, during: impl Fn(&CommandSpec<'_>)) -> Result<(), String> {
    let spec = CommandSpec {
        command: "node migrate.js",
        dir: Path::new("/"),
        checkout: Path::new("/"),
        env: &[],
        timeout: Duration::from_secs(1),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
        services: None,
    };
    let runner = During(during);
    let (apps, project, revision) = (&server.apps, "prj_1", "rev_1");
    AsTheApp { apps, runner: &runner, project, revision, production }
        .run(&spec)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// `links`, in a table that routes nothing.
fn unrouted(links: &[(&str, u16, &[&str])]) -> Value {
    let mut table = table("", links);
    table["routes"] = json!([]);
    table
}

/// The ports inside of the services `spec` was given.
fn reaches(spec: &CommandSpec<'_>) -> Vec<u16> {
    spec.services.iter().flat_map(|services| &services.ports).map(|port| port.inside).collect()
}

/// `CallerPortsMC.must-fail-command.cfg`: no app of the revision runs and no table routes it.
#[test]
fn a_services_port_is_not_taken_back_while_any_command_of_its_revision_runs() {
    let server = Server::new("agent-commands-count");
    let (linked, unlinked) = (unrouted(&[("db", 5432, BOTH)]), unrouted(&[("db", 5432, &[])]));
    server.has(&linked);
    let ran = Cell::new(0);
    run(&server, Some(true), |spec| {
        let given = server.listed();
        let services = spec.services.unwrap();
        assert_eq!(services.ports.first().unwrap().on_server, given.first().unwrap().port);
        assert!(std::fs::read_to_string(&services.hosts).unwrap().contains(" db.services.internal\n"));
        run(&server, Some(true), |second| {
            assert_eq!(second.services, spec.services, "both on the revision's one port");
            server.turn(&unlinked);
            assert_eq!(server.listed(), given, "while both run");
            server.has(&linked);
            ran.set(ran.get() + 1);
        })
        .unwrap();
        server.turn(&unlinked);
        assert_eq!(server.listed(), given, "the first still runs");
        ran.set(ran.get() + 1);
    })
    .unwrap();
    assert_eq!(ran.get(), 2);
    server.turn(&unlinked);
    assert_eq!(server.listed(), [], "nothing of it runs");
}

/// `CallerPortsMC.must-fail-command-eager.cfg`.
#[test]
fn a_command_the_router_does_not_listen_for_fails_before_it_starts_and_says_why() {
    let server = Server::new("agent-commands-old-router");
    server.has(&unrouted(&[("db", 5432, BOTH)]));
    server.knows_services.store(false, Ordering::Relaxed);
    let why = run(&server, Some(true), |_| panic!("it runs without its database")).unwrap_err();
    assert!(why.starts_with("could not start `node migrate.js`: it has no way to db,"), "{why}");
    server.turn(&unrouted(&[]));
    assert_eq!(server.listed(), [], "it counts no longer");
}

#[test]
fn a_command_reaches_the_services_linked_in_its_environment_alone() {
    let production: &[(&str, u16, &[&str])] = &[("db", 5432, &["production"])];
    for (what, table, of_a_build, wanted) in [
        ("production's release", unrouted(production), Some(true), &[5432][..]),
        ("a preview's release", unrouted(production), Some(false), &[]),
        ("production's", table("production", production), None, &[5432]),
        ("a preview's", table("preview", production), None, &[]),
        ("of a project that is not linked", table("production", &[("db", 5432, &[])]), None, &[]),
        ("of one no address leads to, not linked", unrouted(&[("db", 5432, &[])]), None, &[]),
    ] {
        let server = Server::new("agent-commands-environment");
        server.has(&table);
        let reached = RefCell::new(None);
        run(&server, of_a_build, |spec| *reached.borrow_mut() = Some(reaches(spec))).unwrap();
        assert_eq!(reached.into_inner().as_deref(), Some(wanted), "{what}");
        assert_eq!(server.listed().len(), wanted.len(), "{what}");
    }
    let server = Server::new("agent-commands-unknown");
    server.has(&unrouted(production));
    let why = run(&server, None, |_| panic!("it runs without its database")).unwrap_err();
    assert!(why.contains("no address leads to rev_1 on this server any more"), "{why}");
}

/// shop, which installs, builds and migrates.
const SHOP: [(&str, &str); 2] = [
    ("Procfile", "worker: node jobs.js\nrelease: node migrate.js\n"),
    ("package.json", r#"{"scripts": {"build": "tsc"}}"#),
];

/// An agent whose production `rev_1` and whose build of `rev_2` are linked to a database, on a server where apps run in
/// containers or, not `contained`, as plain processes.
fn linked_agent(data: &TempDir, contained: bool, files: &[(&str, &str)]) -> (Agent, Arc<ScriptedRunner>) {
    let runtime = Arc::new(MemoryRuntime::default());
    if contained {
        runtime.take_calls();
    }
    let mut agent = crate::tests::stranded(data, runtime);
    std::fs::write(data.path().join("routes.json"), table("production", &[("db", 5432, BOTH)]).to_string())
        .unwrap();
    router_beside(Arc::get_mut(&mut agent.apps).unwrap(), data.path(), &Arc::new(AtomicBool::new(true)));
    let runner = Arc::new(ScriptedRunner::default());
    agent.runner = Arc::clone(&runner) as _;
    agent.source = Box::new(FixtureSource::new("acme/shop", files));
    (agent, runner)
}

fn job(work: &Value) -> AssignedJob {
    let work: Work = serde_json::from_value(work.clone()).unwrap();
    AssignedJob { id: "job_1".to_owned(), work, lease_seconds: 60 }
}

/// Which commands the agent ran, each with whether it was given a way to the database.
fn ran(runner: &ScriptedRunner) -> Vec<(String, bool)> {
    runner.ran().into_iter().zip(runner.services().iter().map(Option::is_some)).collect()
}

/// A build deploys shop, a run and a cron's command follow: on a server with containers, and on one without.
#[test]
fn a_release_command_a_run_and_a_cron_reach_the_database_and_an_install_and_a_build_command_do_not() {
    for contained in [true, false] {
        let data = TempDir::new("agent-commands-jobs");
        let (agent, runner) = linked_agent(&data, contained, &SHOP);
        let build = json!({"kind": "build", "project": "prj_1", "revision": "rev_2", "repo": "acme/shop",
            "branch": "main", "production": true});
        agent.work(&job(&build), &mut Worked::default()).unwrap();
        let run = json!({"kind": "run", "project": "prj_1", "revision": "rev_1", "command": "node seed.js"});
        agent.work(&job(&run), &mut Worked::default()).unwrap();
        let due = weft_application::DueCron {
            project: "prj_1".to_owned(),
            revision: "rev_1".to_owned(),
            host: "shop.test".to_owned(),
            task: weft_domain::CronTask::Command("node digest.js".to_owned()),
        };
        agent.one_off().run_cron(&due, "node digest.js", "cron-1");
        let ran = ran(&runner);
        let given = |command: &str| ran.iter().any(|(ran, given)| ran == command && *given);
        for command in ["node migrate.js", "node seed.js", "node digest.js"] {
            assert_eq!(given(command), contained, "{command}: {ran:?}");
        }
        assert_eq!(ran.len(), 5, "an install and a build command before them: {ran:?}");
        assert!(ran.iter().take(2).all(|(_, given)| !given), "{ran:?}");
        let listed = data.path().join(weft_contracts::CALLERS_FILE).exists();
        assert_eq!(listed, contained, "a server of plain processes gives no port");
    }
}

/// Looks, as it builds, at whether the server gave the revision a port: there is no other way to a service.
struct Buildah(std::path::PathBuf);

impl ImageBuilder for Buildah {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        assert!(!self.0.exists(), "a step of the Dockerfile may run now");
        std::fs::create_dir_all(build.rootfs).unwrap();
        Ok(ImageConfig { cmd: vec!["/shop".to_owned()], ..ImageConfig::default() })
    }
}

#[test]
fn no_port_is_given_while_a_dockerfiles_steps_run() {
    let data = TempDir::new("agent-commands-dockerfile");
    let (mut agent, runner) = linked_agent(&data, true, &[("Dockerfile", "FROM scratch\nRUN /migrate\n")]);
    agent.images = Some(Arc::new(Buildah(data.path().join(weft_contracts::CALLERS_FILE))));
    let build = json!({"kind": "build", "project": "prj_1", "revision": "rev_2", "repo": "acme/shop",
        "branch": "main", "production": true, "worker_only": true});
    agent.work(&job(&build), &mut Worked::default()).unwrap();
    assert_eq!(ran(&runner), [], "nothing runs but the image's own build");
    assert!(data.path().join(weft_contracts::CALLERS_FILE).exists(), "its app is given one");
}
