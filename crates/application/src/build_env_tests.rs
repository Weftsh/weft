use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use weft_domain::{
    BranchLabel, ProjectId, ProjectSlug, RepoRef, preview_host, production_host, project_scope,
};
use weft_ports::Fetched;

use super::*;

fn shop_urls(branch: &str) -> weft_domain::DeployUrls {
    let id = ProjectId::parse("prj_shop").unwrap();
    let scope = project_scope(&id);
    let slug = ProjectSlug::parse("shop").unwrap();
    weft_domain::DeployUrls {
        branch: preview_host(&BranchLabel::from_branch(branch), &slug, &scope, "preview.weft.app"),
        production: production_host(&slug, &scope, "weft.app"),
    }
}

/// What `branch` of acme/shop's build commands run with, beside `env`.
fn commands_env(branch: &str, env: &[(&str, &str)]) -> Vec<(String, String)> {
    built_env(branch, false, env)
}

/// The same, for a build told it is on Vercel or not.
fn built_env(branch: &str, off_vercel: bool, env: &[(&str, &str)]) -> Vec<(String, String)> {
    framework_env(None, branch, off_vercel, env)
}

/// The same, for a build of `framework`.
fn framework_env(
    framework: Option<&str>,
    branch: &str,
    off_vercel: bool,
    env: &[(&str, &str)],
) -> Vec<(String, String)> {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let project = BTreeMap::new();
    let urls = shop_urls(branch);
    let said = weft_domain::GitHubIds::new(Some(117_716_146), Some("ada"), None);
    let request = BuildRequest {
        repo: &repo,
        branch,
        commit: None,
        token: None,
        workdir: Path::new("/data/builds/prj_shop/rev_1"),
        root: None,
        timeout: Duration::from_secs(60),
        env: &project,
        log: None,
        pushed: true,
        production: branch == "main",
        release: crate::ReleaseCommand::First,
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
    let env: Vec<(String, String)> = env.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    let build = weft_domain::BuildSettings {
        framework: framework.map(ToOwned::to_owned),
        off_vercel,
        ..weft_domain::BuildSettings::default()
    };
    let spec = DeploySpec { build, ..DeploySpec::empty(weft_domain::ConfigKind::Vercel) };
    let fetched = Fetched::commit("0123abc");
    let theirs = BTreeMap::from([("DATABASE_URL".to_owned(), "postgres://let-me-in".to_owned())]);
    let shown = format!("{:?}", BuildRequest { env: &theirs, ..request });
    assert!(shown.contains("DATABASE_URL") && !shown.contains("let-me-in"), "a value is shown: {shown}");
    for_commands(&request, Some(&fetched), &spec, &env)
}

fn values<'a>(env: &'a [(String, String)], key: &str) -> Vec<&'a str> {
    env.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect()
}

#[test]
fn gives_a_build_the_variables_vercel_gives_its_builds() {
    let env = commands_env("feature/login", &[]);
    assert_eq!((values(&env, "VERCEL"), values(&env, "CI")), (vec!["1"], vec!["1"]));
    assert_eq!(
        (values(&env, "VERCEL_ENV"), values(&env, "VERCEL_TARGET_ENV")),
        (vec!["preview"], vec!["preview"])
    );
    assert_eq!(values(&env, "VERCEL_GIT_PROVIDER"), ["github"]);
    assert_eq!(
        (values(&env, "VERCEL_GIT_REPO_OWNER"), values(&env, "VERCEL_GIT_REPO_SLUG")),
        (vec!["acme"], vec!["shop"])
    );
    assert_eq!(values(&env, "VERCEL_GIT_COMMIT_REF"), ["feature/login"]);
    assert_eq!(values(&env, "VERCEL_GIT_COMMIT_SHA"), ["0123abc"]);
    assert_eq!(
        (values(&env, "VERCEL_PROJECT_ID"), values(&env, "VERCEL_DEPLOYMENT_ID")),
        (vec!["prj_shop"], vec!["rev_1"])
    );
    let urls = shop_urls("feature/login");
    assert_eq!(
        (values(&env, "VERCEL_URL"), values(&env, "VERCEL_BRANCH_URL")),
        (vec![urls.branch.as_str()], vec![urls.branch.as_str()])
    );
    assert_eq!(values(&env, "VERCEL_PROJECT_PRODUCTION_URL"), [urls.production.as_str()]);
    assert!(values(&env, "VERCEL_GIT_PREVIOUS_SHA").is_empty(), "the ignoreCommand's alone");
    assert_eq!(
        (values(&env, "VERCEL_GIT_REPO_ID"), values(&env, "VERCEL_GIT_COMMIT_AUTHOR_LOGIN")),
        (vec!["117716146"], vec!["ada"]),
        "what GitHub said of the push (decision 0142)"
    );
    assert_eq!(values(&env, "VERCEL_GIT_PULL_REQUEST_ID"), [""], "no pull request open from the branch");
    assert_eq!(values(&commands_env("main", &[]), "VERCEL_ENV"), ["production"]);
    assert!(values(&env, "GIT_CONFIG_COUNT").is_empty(), "git's trust is the ignoreCommand's alone");
}

#[test]
fn lets_the_projects_own_variables_win_once_each() {
    let env = commands_env("main", &[("CI", "0"), ("VERCEL_ENV", "staging"), ("API", "x")]);
    assert_eq!((values(&env, "CI"), values(&env, "VERCEL_ENV")), (vec!["0"], vec!["staging"]));
    assert_eq!((values(&env, "VERCEL"), values(&env, "API")), (vec!["1"], vec!["x"]));
}

#[test]
fn tells_a_build_kept_off_vercel_all_but_that_it_is_on_vercel() {
    let env = built_env("main", true, &[]);
    assert!(values(&env, "VERCEL").is_empty() && values(&env, "VERCEL_ENV").is_empty(), "{env:?}");
    assert_eq!((values(&env, "VERCEL_TARGET_ENV"), values(&env, "CI")), (vec!["production"], vec!["1"]));
    assert_eq!(values(&env, "VERCEL_GIT_COMMIT_REF"), ["main"]);
    let set = built_env("main", true, &[("VERCEL_ENV", "mine")]);
    assert_eq!(values(&set, "VERCEL_ENV"), ["mine"], "the project's own still reaches it");
}

#[test]
fn gives_a_frameworks_build_the_deploys_variables_under_its_prefix() {
    let env = framework_env(Some("nextjs"), "feature/login", false, &[("NEXT_PUBLIC_VERCEL_ENV", "mine")]);
    let urls = shop_urls("feature/login");
    assert_eq!(values(&env, "NEXT_PUBLIC_VERCEL_URL"), [urls.branch.as_str()]);
    assert_eq!(values(&env, "NEXT_PUBLIC_VERCEL_PROJECT_PRODUCTION_URL"), [urls.production.as_str()]);
    assert_eq!(values(&env, "NEXT_PUBLIC_VERCEL_GIT_COMMIT_REF"), ["feature/login"]);
    assert_eq!(values(&env, "NEXT_PUBLIC_VERCEL_ENV"), ["mine"], "the project's own, once");
    assert_eq!(values(&env, "TURBO_CI_VENDOR_ENV_KEY"), ["NEXT_PUBLIC_VERCEL_"]);
    let vite = framework_env(Some("vite"), "main", false, &[]);
    assert_eq!(values(&vite, "VITE_VERCEL_ENV"), ["production"]);
    let kit = framework_env(Some("sveltekit"), "main", false, &[]);
    assert!(kit.iter().all(|(key, _)| key.starts_with("VERCEL") || key == "CI"), "{kit:?}");
}

#[test]
fn copies_for_a_nuxt_build_what_vercel_gives_it_while_keeping_it_off_vercel() {
    let env = framework_env(Some("nuxtjs"), "main", true, &[]);
    assert!(values(&env, "VERCEL").is_empty() && values(&env, "VERCEL_ENV").is_empty(), "{env:?}");
    assert_eq!(values(&env, "NUXT_ENV_VERCEL_ENV"), ["production"], "std-env reads no NUXT_ENV_ variable");
    assert_eq!(values(&env, "NUXT_ENV_VERCEL_URL"), [shop_urls("main").branch.as_str()]);
}
