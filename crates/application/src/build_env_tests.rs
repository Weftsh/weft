use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use weft_domain::RepoRef;

use super::*;

/// What `branch` of acme/shop's build commands run with, beside `env`.
fn commands_env(branch: &str, env: &[(&str, &str)]) -> Vec<(String, String)> {
    built_env(branch, false, env)
}

/// The same, for a build told it is on Vercel or not.
fn built_env(branch: &str, off_vercel: bool, env: &[(&str, &str)]) -> Vec<(String, String)> {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let project = BTreeMap::new();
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
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
    };
    let env: Vec<(String, String)> = env.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    for_commands(&request, Some("0123abc"), off_vercel, &env)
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
