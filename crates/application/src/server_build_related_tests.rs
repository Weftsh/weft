//! The projects a deploy file names as related (decision 0167), through `run_build`: its commands are told where each
//! is reached, as Vercel tells them in `VERCEL_RELATED_PROJECTS`, and an entry that names no project it may name is
//! said.

use std::cell::RefCell;

use weft_domain::{
    BranchLabel, ProjectId, ProjectSlug, RelatedProject, preview_host, production_host, project_scope,
};

use super::*;

/// api, another project of acme/shop's team, with a preview of `feature/cart` ready.
fn api() -> RelatedProject {
    let id = ProjectId::parse("prj_api").unwrap();
    let scope = project_scope(&id);
    let slug = ProjectSlug::parse("api").unwrap();
    RelatedProject {
        id: "prj_api".to_owned(),
        name: "api".to_owned(),
        imported_from: Some("prj_vercel_api".to_owned()),
        production: production_host(&slug, &scope, "weft.test"),
        preview: Some(preview_host(&BranchLabel::from_branch("feature/cart"), &slug, &scope, "preview.test")),
    }
}

/// Builds `feature/cart` of acme/shop from `config`, told of `related` (none: a control plane from before decision 0167
/// says nothing of them): the outcome, and the lines it said.
fn build(
    config: &str,
    related: Option<&[RelatedProject]>,
    runner: &ScriptedRunner,
) -> (BuildOutcome, Vec<String>) {
    let dir = TempDir::new("server-build-related");
    let source = FixtureSource::new("acme/shop", &[("vercel.json", config)]);
    let repo = RepoRef::parse("acme/shop").unwrap();
    let env = BTreeMap::new();
    let request = BuildRequest {
        repo: &repo,
        branch: "feature/cart",
        commit: None,
        token: None,
        workdir: dir.path(),
        root: None,
        timeout: Duration::from_secs(60),
        env: &env,
        log: None,
        pushed: true,
        production: false,
        release: ReleaseCommand::First,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: crate::Deployment {
            project: "prj_shop",
            revision: "rev_1",
            related,
            ..Default::default()
        },
    };
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_owned());
    let outcome = run_build(
        &request,
        &BuildTools {
            source: &source,
            runner,
            release: runner,
            open: &open,
            configs: &CONFIGS,
            detector: &PackageJson,
            images: None,
            cache: None,
            toolchains: None,
            say: &say,
            hooks: None,
            systems: None,
        },
    );
    (outcome, super::runtime::without_progress(said.into_inner()))
}

fn told<'a>(env: &'a [(String, String)], key: &str) -> Vec<&'a str> {
    env.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect()
}

#[test]
fn tells_the_build_where_the_projects_it_names_are_reached_as_vercel_does() {
    let runner = ScriptedRunner::default();
    let config =
        r#"{"buildCommand": "make", "ignoreCommand": "exit 1", "relatedProjects": ["prj_vercel_api"]}"#;
    runner.fail_when("exit 1", "");
    let related = api();
    let (outcome, said) = build(config, Some(std::slice::from_ref(&related)), &runner);
    assert_eq!(outcome.result, Ok(()));
    let expected = format!(
        r#"[{{"project":{{"id":"prj_api","name":"api"}},"production":{{"alias":"{}"}},"preview":{{"branch":"{}"}}}}]"#,
        related.production,
        related.preview.as_deref().unwrap()
    );
    for env in runner.env() {
        assert_eq!(
            told(&env, "VERCEL_RELATED_PROJECTS"),
            [expected.as_str()],
            "the ignoreCommand and the build alike"
        );
    }
    assert!(said.is_empty(), "{said:?}");
    assert!(outcome.spec.unwrap().warnings.is_empty());
}

#[test]
fn says_an_entry_that_names_no_project_it_may_name_and_tells_the_build_of_the_rest() {
    let runner = ScriptedRunner::default();
    let (outcome, said) =
        build(r#"{"buildCommand": "make", "relatedProjects": ["admin", "api"]}"#, Some(&[api()]), &runner);
    let message = "names admin, which is no other public project of this team: the app is told nothing of it";
    assert_eq!(said, [format!("vercel.json: relatedProjects {message}")]);
    let spec = outcome.spec.unwrap();
    let warned: Vec<(&str, &str)> =
        spec.warnings.iter().map(|w| (w.key.as_str(), w.message.as_str())).collect();
    assert_eq!(warned, [("relatedProjects", message)]);
    let env = runner.env().remove(0);
    assert!(told(&env, "VERCEL_RELATED_PROJECTS")[0].contains(r#""name":"api""#));
}

#[test]
fn says_nothing_where_the_control_plane_said_nothing_of_the_teams_projects() {
    let runner = ScriptedRunner::default();
    let (outcome, said) = build(r#"{"buildCommand": "make", "relatedProjects": ["api"]}"#, None, &runner);
    assert!(said.is_empty(), "a control plane from before decision 0167: {said:?}");
    assert!(outcome.spec.unwrap().warnings.is_empty());
    assert!(told(&runner.env().remove(0), "VERCEL_RELATED_PROJECTS").is_empty());
}

#[test]
fn tells_a_build_whose_file_names_none_nothing_of_them() {
    let runner = ScriptedRunner::default();
    let (outcome, said) = build(r#"{"buildCommand": "make"}"#, Some(&[api()]), &runner);
    assert_eq!(outcome.result, Ok(()));
    assert!(said.is_empty());
    assert!(told(&runner.env().remove(0), "VERCEL_RELATED_PROJECTS").is_empty());
}
