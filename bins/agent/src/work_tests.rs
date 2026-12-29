//! A build job as this server's agent works it.

use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
use weft_contracts::RouteEnvironment;
use weft_testkit::TempDir;

use super::*;

/// shop, whose migrations refuse to run a second time.
const SHOP: [(&str, &str); 2] = [
    ("Procfile", "worker: node jobs.js\nrelease: node migrate.js\n"),
    ("package.json", r#"{"scripts": {"build": "tsc"}}"#),
];

fn job(marks: &str) -> AssignedJob {
    let work = format!(
        r#"{{"kind": "build", "project": "prj_1", "revision": "rev_2", "repo": "acme/shop", "branch": "main"{marks}}}"#
    );
    let work = serde_json::from_str(&work).unwrap();
    AssignedJob { id: "job_1".to_owned(), work, lease_seconds: 60 }
}

/// What a server ran to build `job`.
fn built(job: &AssignedJob) -> Vec<String> {
    let data = TempDir::new("agent-work");
    let runner = std::sync::Arc::new(ScriptedRunner::default());
    let mut agent = crate::tests::stranded(&data, std::sync::Arc::new(MemoryRuntime::default()));
    agent.source = Box::new(FixtureSource::new("acme/shop", &SHOP));
    agent.runner = std::sync::Arc::clone(&runner) as _;
    let workdir = data.path().join("builds/prj_1/rev_2");
    std::fs::create_dir_all(&workdir).unwrap();
    let spec = agent.build_here(job, &workdir, &data.path().join("log"), &mut Worked::default());
    let spec = spec.unwrap().expect("nothing skips it");
    assert_eq!(spec.build.release_command.as_deref(), Some("node migrate.js"), "the deploy still names it");
    runner.ran()
}

#[test]
fn runs_the_release_command_of_a_first_build_and_not_of_the_same_deployment_built_again() {
    let first = built(&job(""));
    assert_eq!(first.last().map(String::as_str), Some("node migrate.js"));
    let rest: Vec<String> = first.iter().take(first.len() - 1).cloned().collect();
    assert!(!rest.is_empty(), "it installs and builds first: {first:?}");
    assert_eq!(built(&job(r#", "again": true"#)), rest, "a rebuild, on the server its app moved to, say");
    assert_eq!(built(&job(r#", "built_ahead": true"#)), rest, "a build server ran it as it built ahead");
}

/// Works a rebuild, of a commit or of none, on a server that cannot ask for its team's bucket: how it ended and what it
/// ran.
fn built_again(of_a_commit: bool) -> (Result<(), String>, Vec<String>) {
    let data = TempDir::new("agent-work-again");
    let runner = std::sync::Arc::new(ScriptedRunner::default());
    let mut agent = crate::tests::stranded(&data, std::sync::Arc::new(MemoryRuntime::default()));
    let source = FixtureSource::new("acme/shop", &SHOP);
    let commit = format!(r#", "commit": "{}""#, source.commit(&SHOP));
    agent.source = Box::new(source);
    agent.runner = std::sync::Arc::clone(&runner) as _;
    let job = job(&format!(r#", "again": true{}"#, if of_a_commit { &commit } else { "" }));
    let done = agent.work(&job, &mut Worked::default());
    let left = std::fs::read_dir(data.path().join("builds/prj_1/rev_2")).unwrap().count();
    assert!(done.is_ok() || left == 0, "a job that failed left {left} files where its build goes");
    (done, runner.ran())
}

/// A folder's deploy has no commit (decision 0096): the tip of its branch is another app than the one deployed.
#[test]
fn never_clones_the_branch_of_a_folders_deployment_it_is_asked_for_again() {
    let (done, ran) = built_again(false);
    let why = done.unwrap_err();
    assert!(
        why.starts_with(
            "it has no commit to build again (it was deployed from a folder, say), so its build can only be taken from \
             the team's bucket, and could not be: the control plane could not say which"
        ),
        "{why}"
    );
    assert_eq!(ran, Vec::<String>::new(), "nothing is built");
    let (_, ran) = built_again(true);
    assert!(!ran.is_empty(), "one with a commit is built again from it");
}

/// Why the code could not be fetched holds what git said, which is kept on the deployment as the build's log is.
#[test]
fn takes_the_apps_variables_out_of_why_its_code_was_not_fetched() {
    let data = TempDir::new("agent-work-unfetched");
    let mut agent = crate::tests::stranded(&data, std::sync::Arc::new(MemoryRuntime::default()));
    agent.source = Box::new(FixtureSource::new("acme/other", &SHOP));
    let done = agent.work(&job(r#", "env": {"STORE": "acme/shop"}"#), &mut Worked::default());
    let why = done.unwrap_err();
    assert!(why.starts_with("[redacted] at main was not found"), "{why}");
}

/// Before any table names it: the control plane here answers nothing.
#[test]
fn a_builds_processes_start_with_the_memory_its_job_says_or_what_every_app_of_its_environment_gets() {
    for (marks, memory_mb) in [
        (r#", "memory_mb": 128"#, 128),
        (r#", "memory_mb": 128, "production": true"#, 128),
        ("", 256),
        (r#", "production": true"#, 512),
    ] {
        let data = TempDir::new("agent-work-memory");
        let runtime = std::sync::Arc::new(MemoryRuntime::default());
        let mut agent = crate::tests::stranded(&data, std::sync::Arc::clone(&runtime));
        agent.source = Box::new(FixtureSource::new("acme/shop", &SHOP));
        agent.apps.building("prj_1/rev_2".to_owned());
        agent.work(&job(marks), &mut Worked::default()).unwrap();
        let held = || runtime.spec("prj_1.rev_2.worker").unwrap().limits.memory_mb;
        assert_eq!(held(), memory_mb, "{marks}");
        assert!(agent.apps.keep_routed(false).is_empty());
        assert_eq!(held(), memory_mb, "{marks}, after a turn with a table that does not name it");
    }
}

/// Before any table names it, too: its services are those of the environment its job says.
#[test]
fn a_builds_processes_start_as_the_environment_its_job_says() {
    for (marks, environment) in
        [("", RouteEnvironment::Preview), (r#", "production": true"#, RouteEnvironment::Production)]
    {
        let data = TempDir::new("agent-work-environment");
        let runtime = std::sync::Arc::new(MemoryRuntime::default());
        runtime.take_calls();
        let mut agent = crate::tests::stranded(&data, runtime);
        // No release command, which would fail: no router answers here (`command_services`).
        let files = [("Procfile", "worker: node jobs.js\n")];
        agent.source = Box::new(FixtureSource::new("acme/shop", &files));
        let link = |to: &str| serde_json::json!({"project": "prj_1", "environment": to});
        let db = serde_json::json!({"id": "svc_db", "name": "db", "port": 5432, "server": "srv_1",
            "links": [link("production"), link("preview")]});
        let table = serde_json::json!({"routes": [], "services": {"services": [db]}});
        std::fs::write(data.path().join("routes.json"), table.to_string()).unwrap();
        agent.work(&job(marks), &mut Worked::default()).unwrap();
        let listed = std::fs::read(data.path().join(weft_contracts::CALLERS_FILE)).unwrap();
        let listed: weft_contracts::CallerPorts = serde_json::from_slice(&listed).unwrap();
        let given: Vec<_> = listed.services.iter().map(|given| given.environment).collect();
        assert_eq!(given, [environment], "{marks}");
    }
}
