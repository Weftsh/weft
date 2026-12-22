//! A build job as this server's agent works it.

use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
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
