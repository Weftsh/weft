//! A deploy's release command (a Procfile's `release:`): run last, once per revision, where it is first built, and
//! not again where a production is built again as a spread (decision 0178).

use super::*;

const RELEASE: [(&str, &str); 1] =
    [("Procfile", "web: node server.js\nrelease: npx prisma migrate deploy\n")];

#[test]
fn runs_the_release_command_last_and_fails_the_build_when_it_fails() {
    let source = FixtureSource::new("acme/shop", &RELEASE);
    let runner = ScriptedRunner::default();
    assert_eq!(build(&source, &runner).result, Ok(()));
    assert_eq!(runner.ran(), ["npx prisma migrate deploy"]);
    runner.fail_when("migrate", "Error: P3009 migrate found failed migrations");
    let reason = build(&source, &runner).result.unwrap_err();
    assert!(reason.starts_with("`npx prisma migrate deploy` exited with 1"), "{reason}");
}

#[test]
fn a_spreads_build_runs_no_release_command_but_keeps_it_in_the_deploy() {
    let source = FixtureSource::new("acme/shop", &RELEASE);
    let runner = ScriptedRunner::default();
    let outcome = build_full(&source, &runner, &BTreeMap::new(), (None, false));
    assert_eq!(outcome.result, Ok(()));
    assert!(runner.ran().is_empty(), "ran {:?}", runner.ran());
    let kept = outcome.spec.and_then(|spec| spec.build.release_command);
    assert_eq!(kept.as_deref(), Some("npx prisma migrate deploy"), "the deploy still says what its home ran");
}
