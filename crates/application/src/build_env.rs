//! What a build's commands see besides the project's own variables (decision 0138): the variables Vercel gives every
//! build, which the frameworks made for it read (`@sveltejs/adapter-auto` picks its Vercel adapter by `VERCEL`, which
//! also lets `@sveltejs/adapter-vercel` build on any Node), but for the two that tell a Nitro or Nuxt build it is on
//! Vercel's platform, where Weft runs their Node server instead.

use crate::server_build::BuildRequest;

/// The variables Vercel gives a build and its Ignored Build Step, as decision 0068 lists them: production's or a
/// preview's, and the repository, branch and commit it built.
pub(crate) fn vercel(request: &BuildRequest<'_>, commit: Option<&str>) -> Vec<(String, String)> {
    let environment = if request.production { "production" } else { "preview" };
    let mut vars = vec![
        ("VERCEL", "1".to_owned()),
        ("CI", "1".to_owned()),
        ("VERCEL_ENV", environment.to_owned()),
        ("VERCEL_TARGET_ENV", environment.to_owned()),
        ("VERCEL_GIT_PROVIDER", "github".to_owned()),
        ("VERCEL_GIT_REPO_OWNER", request.repo.owner().to_owned()),
        ("VERCEL_GIT_REPO_SLUG", request.repo.name().to_owned()),
        ("VERCEL_GIT_COMMIT_REF", request.branch.to_owned()),
    ];
    if let Some(commit) = commit {
        vars.push(("VERCEL_GIT_COMMIT_SHA", commit.to_owned()));
    }
    vars.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

/// What tells a build it is on Vercel's platform: std-env, which Nitro and Nuxt's modules ask, reads either as Vercel
/// (`NOW_BUILDER` too, which Vercel no longer gives).
const ON_VERCEL: [&str; 2] = ["VERCEL", "VERCEL_ENV"];

/// What the install, build and release commands run with: Vercel's variables, but for [`ON_VERCEL`] when the build is
/// `off_vercel`, then `env` (the deploy file's build variables and the project's own), which win over them.
pub(crate) fn for_commands(
    request: &BuildRequest<'_>,
    commit: Option<&str>,
    off_vercel: bool,
    env: &[(String, String)],
) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = vercel(request, commit)
        .into_iter()
        .filter(|(key, _)| !(off_vercel && ON_VERCEL.contains(&key.as_str())))
        .filter(|(key, _)| !env.iter().any(|(set, _)| set == key))
        .collect();
    all.extend(env.iter().cloned());
    all
}

#[cfg(test)]
#[path = "build_env_tests.rs"]
mod tests;
