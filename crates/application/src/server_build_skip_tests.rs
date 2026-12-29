//! The deploys a project's own rules skip (decision 0068), through `run_build`.

use weft_domain::{BranchLabel, ProjectId, ProjectSlug, preview_host, project_scope};

use super::*;

/// Builds `branch` of acme/shop, as a push would start it when `pushed`.
fn deploy(source: &FixtureSource, runner: &ScriptedRunner, branch: &str, pushed: bool) -> BuildOutcome {
    let dir = TempDir::new("server-build-skip");
    let repo = RepoRef::parse("acme/shop").unwrap();
    let env =
        BTreeMap::from([("VERCEL_ENV".to_owned(), "mine".to_owned()), ("API".to_owned(), "x".to_owned())]);
    let id = ProjectId::parse("prj_shop").unwrap();
    let urls = weft_domain::DeployUrls {
        branch: preview_host(
            &BranchLabel::from_branch("feature/login"),
            &ProjectSlug::parse("shop").unwrap(),
            &project_scope(&id),
            "preview.weft.app",
        ),
        production: "shop.example".to_owned(),
    };
    let said = weft_domain::GitHubIds::new(Some(117_716_146), Some("ada"), None);
    let request = BuildRequest {
        repo: &repo,
        branch,
        commit: None,
        token: None,
        workdir: dir.path(),
        root: None,
        timeout: Duration::from_secs(60),
        env: &env,
        log: Some(Path::new(LOG)),
        pushed,
        production: branch == "main",
        release: ReleaseCommand::First,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment {
            project: "prj_shop",
            revision: "rev_1",
            urls: Some(&urls),
            previous: Some("0ld"),
            github: Some(&said),
            related: None,
        },
    };
    run_build(
        &request,
        &BuildTools {
            source,
            runner,
            release: runner,
            open: &open,
            configs: &CONFIGS,
            detector: &PackageJson,
            images: None,
            cache: None,
            toolchains: None,
            say: &|_| {},
            hooks: None,
            systems: None,
        },
    )
}

#[test]
fn skips_a_pushed_branch_whose_deploys_are_turned_off_and_runs_nothing() {
    let config = r#"{"buildCommand": "make", "git": {"deploymentEnabled": {"docs/*": false}}}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let runner = ScriptedRunner::default();
    let skipped = deploy(&source, &runner, "docs/intro", true);
    let why = "vercel.json's git.deploymentEnabled turns off deploys of `docs/intro`";
    assert_eq!((skipped.result, skipped.skipped.as_deref()), (Ok(()), Some(why)));
    assert!(runner.ran().is_empty(), "{:?}", runner.ran());
    let built = deploy(&source, &runner, "main", true);
    assert_eq!((built.result, built.skipped), (Ok(()), None));
    assert_eq!(runner.ran(), ["make"]);
}

#[test]
fn skips_a_push_its_ignore_command_exits_0_for_and_builds_one_it_exits_1_for() {
    let config = r#"{"buildCommand": "make", "ignoreCommand": "git diff --quiet HEAD^ HEAD ./"}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let runner = ScriptedRunner::default();
    let skipped = deploy(&source, &runner, "main", true);
    let why = "`git diff --quiet HEAD^ HEAD ./` exited 0: vercel.json's ignoreCommand skips this deploy";
    assert_eq!(skipped.skipped.as_deref(), Some(why));
    assert_eq!(runner.ran(), ["git diff --quiet HEAD^ HEAD ./"], "and nothing after it");
    assert_eq!(runner.outputs(), [Some(LOG.into())], "its output is in the build's log");
    runner.fail_when("git diff", "");
    let built = deploy(&source, &runner, "main", true);
    assert_eq!((built.result, built.skipped), (Ok(()), None));
    assert_eq!(runner.ran().last().map(String::as_str), Some("make"));
}

#[test]
fn gives_the_ignore_command_what_vercel_gives_it_and_the_projects_variables() {
    let config = r#"{"buildCommand": "make", "ignoreCommand": "exit 1"}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let runner = ScriptedRunner::default();
    runner.fail_when("exit 1", "");
    let outcome = deploy(&source, &runner, "feature/login", true);
    let commit = outcome.commit.unwrap();
    let env = runner.env().remove(0);
    let value = |key: &str| env.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect::<Vec<_>>();
    assert_eq!(value("VERCEL_ENV"), ["preview"], "Vercel's word, once, over the project's own");
    assert_eq!(value("VERCEL_GIT_COMMIT_REF"), ["feature/login"]);
    assert_eq!(value("VERCEL_GIT_COMMIT_SHA"), [commit.as_str()]);
    assert_eq!((value("VERCEL_GIT_REPO_OWNER"), value("VERCEL_GIT_REPO_SLUG")), (vec!["acme"], vec!["shop"]));
    assert_eq!(
        (value("VERCEL"), value("CI"), value("VERCEL_GIT_PROVIDER")),
        (vec!["1"], vec!["1"], vec!["github"])
    );
    assert_eq!((value("GIT_CONFIG_KEY_0"), value("GIT_CONFIG_VALUE_0")), (vec!["safe.directory"], vec!["*"]));
    assert_eq!(value("API"), ["x"], "the project's own variables too");
    assert_eq!(value("VERCEL_GIT_PREVIOUS_SHA"), ["0ld"], "the commit its branch last went live with");
    assert_eq!(
        (
            value("VERCEL_GIT_REPO_ID"),
            value("VERCEL_GIT_COMMIT_AUTHOR_LOGIN"),
            value("VERCEL_GIT_PULL_REQUEST_ID")
        ),
        (vec!["117716146"], vec!["ada"], vec![""]),
        "what GitHub said of the push (decision 0142)"
    );
    let id = ProjectId::parse("prj_shop").unwrap();
    let preview = preview_host(
        &BranchLabel::from_branch("feature/login"),
        &ProjectSlug::parse("shop").unwrap(),
        &project_scope(&id),
        "preview.weft.app",
    );
    assert_eq!(value("VERCEL_URL"), [preview.as_str()]);
    assert_eq!(
        (value("VERCEL_PROJECT_ID"), value("VERCEL_DEPLOYMENT_ID")),
        (vec!["prj_shop"], vec!["rev_1"])
    );
    let build_env = runner.env().remove(1);
    let built =
        |key: &str| build_env.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect::<Vec<_>>();
    assert_eq!(built("VERCEL_GIT_COMMIT_REF"), ["feature/login"], "the build sees Vercel's variables too");
    assert_eq!(built("VERCEL_PROJECT_PRODUCTION_URL"), ["shop.example"]);
    assert!(built("VERCEL_GIT_PREVIOUS_SHA").is_empty(), "Vercel tells the Ignored Build Step alone");
    assert_eq!(built("VERCEL_ENV"), ["mine"], "with the project's own winning (decision 0138)");
    assert!(built("GIT_CONFIG_KEY_0").is_empty(), "git trusts the checkout for the ignoreCommand alone");
}

#[test]
fn builds_a_deploy_someone_asked_for_whatever_the_rules_say() {
    let config = r#"{"buildCommand": "make", "ignoreCommand": "true", "git": {"deploymentEnabled": false}}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let runner = ScriptedRunner::default();
    let built = deploy(&source, &runner, "main", false);
    assert_eq!((built.result, built.skipped), (Ok(()), None));
    assert_eq!(runner.ran(), ["make"], "the ignoreCommand is not run");
    let warnings = built.spec.unwrap().warnings;
    assert!(warnings.is_empty(), "nothing says the rules were not applied: {warnings:?}");
}

#[test]
fn the_ignore_command_and_the_build_are_told_what_the_commit_says_and_the_outcome_keeps_it() {
    let config = r#"{"buildCommand": "make", "ignoreCommand": "./skip-if-asked"}"#;
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    source.note_newest("Fix the cart [skip deploy]\n", "Ada Lovelace");
    let runner = ScriptedRunner::default();
    runner.fail_when("skip-if-asked", "");
    let built = deploy(&source, &runner, "main", true);
    assert_eq!((built.result, built.skipped), (Ok(()), None));
    assert_eq!(runner.ran(), ["./skip-if-asked", "make"]);
    for env in runner.env() {
        let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        assert_eq!(get("VERCEL_GIT_COMMIT_MESSAGE").as_deref(), Some("Fix the cart [skip deploy]"));
        assert_eq!(get("VERCEL_GIT_COMMIT_AUTHOR_NAME").as_deref(), Some("Ada Lovelace"));
    }
    assert_eq!(built.note, Some(CommitNote::new("Fix the cart [skip deploy]", "Ada Lovelace")));
}
