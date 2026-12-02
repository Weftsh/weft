use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::VercelJson;
use weft_adapter_fakes::{FixtureSource, MemoryFiles, ScriptedRunner};
use weft_domain::ConfigKind;
use weft_testkit::TempDir;

use super::*;

const CONFIGS: [&dyn ConfigSource; 2] = [&VercelJson, &Procfile];

/// Reads the checkout from disk, as the agent does, through the fake's files written there.
fn open(dir: &Path) -> Box<dyn RepoFiles> {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let files: Vec<(String, String)> = ["vercel.json", "Procfile"]
        .iter()
        .filter_map(|name| read(name).map(|t| ((*name).to_owned(), t)))
        .collect();
    let pairs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    Box::new(MemoryFiles::new(&pairs))
}

fn build(source: &FixtureSource, runner: &ScriptedRunner) -> BuildOutcome {
    let dir = TempDir::new("server-build");
    let repo = RepoRef::parse("acme/shop").unwrap();
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        workdir: dir.path(),
        timeout: Duration::from_secs(60),
    };
    run_build(&request, &BuildTools { source, runner, open: &open, configs: &CONFIGS })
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
        Err("acme/shop at main was not found, or this server may not read it".to_owned())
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
fn builds_nothing_for_a_repository_without_config_yet() {
    let source = FixtureSource::new("acme/shop", &[("index.html", "<h1>hi</h1>")]);
    let runner = ScriptedRunner::default();
    assert_eq!(build(&source, &runner), BuildOutcome { result: Ok(()), spec: None });
    assert!(runner.ran().is_empty());
}
