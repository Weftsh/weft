//! What a build's commands see besides the project's own variables (decision 0138): the variables Vercel gives every
//! build, which the frameworks made for it read (`@sveltejs/adapter-auto` picks its Vercel adapter by `VERCEL`, which
//! also lets `@sveltejs/adapter-vercel` build on any Node), but for the two that tell a Nitro or Nuxt build it is on
//! Vercel's platform, where Weft runs their Node server instead.

use weft_domain::VercelEnv;

use crate::server_build::BuildRequest;

/// The variables Vercel gives a build and its Ignored Build Step (decisions 0068, 0139): production's or a preview's,
/// which deploy of which project it is, where it is reached, and the repository, branch and commit it built.
pub(crate) fn vercel(request: &BuildRequest<'_>, commit: Option<&str>) -> Vec<(String, String)> {
    VercelEnv {
        production: request.production,
        project: request.deployment.project,
        deployment: request.deployment.revision,
        repo: request.repo,
        branch: request.branch,
        commit,
        urls: request.deployment.urls,
    }
    .build()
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
