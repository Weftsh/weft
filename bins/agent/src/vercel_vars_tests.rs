use std::collections::BTreeMap;

use weft_contracts::{AssignedJob, Work};
use weft_domain::{
    CommitNote, ConfigKind, DeploySpec, DeployUrls, EnvTarget, ImageConfig, Job, JobId, JobKind, Lease,
    ProjectId, RelatedProject, RepoRef, RevisionId, Timestamp,
};
use weft_testkit::TempDir;

use super::*;

fn build_job() -> AssignedJob {
    let kind = JobKind::Build {
        project: ProjectId::parse("prj_shop").unwrap(),
        revision: RevisionId::parse("rev_1").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        branch: "feature/login".to_owned(),
        environment: EnvTarget::Preview,
        commit: None,
        root: None,
        pushed: false,
        again: None,
        ahead: false,
    };
    let job = Job {
        id: JobId::parse("job_1").unwrap(),
        kind,
        lease: Lease::new(3, 10),
        created_at: Timestamp::from_millis(0),
    };
    let urls = DeployUrls {
        branch: "feature-login--shop.preview.weft.app".to_owned(),
        production: "shop.example".to_owned(),
    };
    AssignedJob::of(&job, 60, BTreeMap::new()).reached_at(Some(urls), Some("0ld".to_owned()))
}

#[test]
fn keeps_what_vercel_tells_a_running_app_and_lets_the_projects_own_win() {
    let data = TempDir::new("vercel-vars");
    std::fs::create_dir_all(data.path().join("builds/prj_shop")).unwrap();
    let made = Made {
        commit: Some("abc".to_owned()),
        note: Some(CommitNote::new("Fix the cart\n\nIt dropped the last item.", "Ada Lovelace")),
    };
    let vars = of_build(&build_job().work, &DeploySpec::empty(ConfigKind::Detected), &made);
    keep(data.path(), "prj_shop", "rev_1", &vars).unwrap();
    let mut env =
        BTreeMap::from([("VERCEL_ENV".to_owned(), "mine".to_owned()), ("API".to_owned(), "x".to_owned())]);
    under(data.path(), "prj_shop", "rev_1", &mut env);
    let get = |key: &str| env.get(key).map(String::as_str);
    assert_eq!((get("VERCEL"), get("CI")), (Some("1"), None));
    assert_eq!((get("VERCEL_ENV"), get("API")), (Some("mine"), Some("x")), "the project's own win");
    assert_eq!(get("VERCEL_TARGET_ENV"), Some("preview"));
    assert_eq!(get("VERCEL_URL"), Some("feature-login--shop.preview.weft.app"));
    assert_eq!(get("VERCEL_PROJECT_PRODUCTION_URL"), Some("shop.example"));
    assert_eq!((get("VERCEL_PROJECT_ID"), get("VERCEL_DEPLOYMENT_ID")), (Some("prj_shop"), Some("rev_1")));
    assert_eq!(
        (get("VERCEL_GIT_COMMIT_REF"), get("VERCEL_GIT_COMMIT_SHA")),
        (Some("feature/login"), Some("abc"))
    );
    assert_eq!(get("VERCEL_GIT_COMMIT_MESSAGE"), Some("Fix the cart\n\nIt dropped the last item."));
    assert_eq!(get("VERCEL_GIT_COMMIT_AUTHOR_NAME"), Some("Ada Lovelace"));
    assert_eq!(get("VERCEL_GIT_PREVIOUS_SHA"), None, "Vercel tells the Ignored Build Step alone");
}

#[test]
fn a_revision_built_before_has_none_and_a_run_names_none() {
    let data = TempDir::new("vercel-vars-none");
    let mut env = BTreeMap::from([("API".to_owned(), "x".to_owned())]);
    under(data.path(), "prj_shop", "rev_old", &mut env);
    assert_eq!(env.len(), 1);
    let run = Work::Run {
        project: "prj_shop".to_owned(),
        revision: "rev_1".to_owned(),
        command: "true".to_owned(),
    };
    assert!(of_build(&run, &DeploySpec::empty(ConfigKind::Detected), &Made::default()).is_empty());
}

#[test]
fn tells_the_app_what_its_config_names_over_vercels_and_beneath_the_projects_own() {
    let data = TempDir::new("vercel-vars-config");
    std::fs::create_dir_all(data.path().join("builds/prj_shop")).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.env = BTreeMap::from([
        ("VERCEL_ENV".to_owned(), "staging".to_owned()),
        ("GREETING".to_owned(), "hello".to_owned()),
        ("API".to_owned(), "from vercel.json".to_owned()),
    ]);
    let vars = of_build(&build_job().work, &spec, &Made::default());
    assert_eq!(vars.iter().filter(|(key, _)| key == "VERCEL_ENV").count(), 1);
    keep(data.path(), "prj_shop", "rev_1", &vars).unwrap();
    let mut env = BTreeMap::from([("API".to_owned(), "the project's".to_owned())]);
    under(data.path(), "prj_shop", "rev_1", &mut env);
    let get = |key: &str| env.get(key).map(String::as_str);
    assert_eq!((get("VERCEL_ENV"), get("GREETING")), (Some("staging"), Some("hello")));
    assert_eq!((get("API"), get("VERCEL")), (Some("the project's"), Some("1")));
    let mut image = spec;
    image.image = Some(ImageConfig::default());
    let told: Vec<_> =
        of_build(&build_job().work, &image, &Made::default()).into_iter().map(|(key, _)| key).collect();
    assert_eq!(told, ["API", "GREETING", "VERCEL_ENV"], "an image's app is told its config's alone");
}

#[test]
fn an_image_app_is_told_nothing_of_vercel() {
    let mut spec = DeploySpec::empty(ConfigKind::Dockerfile);
    spec.image = Some(ImageConfig::default());
    let made = Made { commit: Some("abc".to_owned()), note: None };
    assert!(of_build(&build_job().work, &spec, &made).is_empty());
}

#[test]
fn tells_the_build_and_the_app_the_projects_its_config_names_once_the_control_plane_hands_them_over() {
    let api = RelatedProject {
        id: "prj_api".to_owned(),
        name: "api".to_owned(),
        imported_from: None,
        production: "api.example".to_owned(),
        preview: Some("feature-login--api.preview.weft.app".to_owned()),
    };
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.related_projects = vec!["api".to_owned()];
    let told = |job: &AssignedJob| {
        let vars = of_build(&job.work, &spec, &Made::default());
        vars.into_iter().find(|(key, _)| key == "VERCEL_RELATED_PROJECTS").map(|(_, value)| value)
    };
    assert_eq!(told(&build_job()), None, "a control plane from before hands none over");
    let handed = build_job().with_related(vec![api.clone()]);
    assert_eq!(
        told(&handed).as_deref(),
        Some(
            r#"[{"project":{"id":"prj_api","name":"api"},"production":{"alias":"api.example"},"preview":{"branch":"feature-login--api.preview.weft.app"}}]"#
        )
    );
    assert_eq!(deployment(&handed.work).related, Some([api].as_slice()), "the build is told them too");
}
