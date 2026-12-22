//! What a build's commands see besides the project's own variables (decision 0138): the variables Vercel gives every
//! build, which the frameworks made for it read (`@sveltejs/adapter-auto` picks its Vercel adapter by `VERCEL`, which
//! also lets `@sveltejs/adapter-vercel` build on any Node), but for the two that tell a Nitro or Nuxt build it is on
//! Vercel's platform, where Weft runs their Node server instead; and their copies under the framework's prefix, which
//! its client code may read (decision 0140); and where the projects its deploy file names as related are reached
//! (decision 0167).

use weft_domain::{DeploySpec, VercelEnv, env_prefix, prefixed, related_projects};
use weft_ports::Fetched;

use crate::server_build::{BuildRequest, BuildTools};

/// The variables Vercel gives a build and its Ignored Build Step (decisions 0068, 0139, 0141, 0142, 0167): production's
/// or a preview's, which deploy of which project it is, where it is reached, and the repository, branch and commit it
/// built, with what the commit says of itself and what GitHub said of the deploy, and where the projects `spec` names
/// as related are reached.
pub(crate) fn vercel(
    request: &BuildRequest<'_>,
    fetched: Option<&Fetched>,
    spec: &DeploySpec,
) -> Vec<(String, String)> {
    let related =
        request.deployment.related.and_then(|known| related_projects(&spec.related_projects, known));
    VercelEnv {
        production: request.production,
        project: request.deployment.project,
        deployment: request.deployment.revision,
        repo: request.repo,
        branch: request.branch,
        commit: fetched.map(|fetched| fetched.commit.as_str()),
        note: fetched.and_then(|fetched| fetched.note.as_ref()),
        github: request.deployment.github,
        urls: request.deployment.urls,
        related: related.as_ref().map(|related| related.var.as_str()),
    }
    .build()
}

/// Says, in the build's log and the deploy's warnings, each project `spec` names as related that is not another project
/// of the team, or is private (decision 0167): the app is told nothing of it, and Vercel's
/// helper falls back to the `defaultHost` the app passes.
pub(crate) fn unknown_related(request: &BuildRequest<'_>, tools: &BuildTools<'_>, spec: &mut DeploySpec) {
    let Some(known) = request.deployment.related else { return };
    let Some(related) = related_projects(&spec.related_projects, known) else { return };
    let file = spec.source.file();
    for entry in related.unknown {
        let message = format!(
            "names {entry}, which is no other public project of this team: the app is told nothing of it"
        );
        (tools.say)(&format!("{file}: relatedProjects {message}"));
        spec.warn(file, "relatedProjects", &message);
    }
}

/// What tells a build it is on Vercel's platform: std-env, which Nitro and Nuxt's modules ask, reads either as Vercel
/// (`NOW_BUILDER` too, which Vercel no longer gives).
const ON_VERCEL: [&str; 2] = ["VERCEL", "VERCEL_ENV"];

/// What the install, build and release commands run with: Vercel's variables, but for [`ON_VERCEL`] when the build is
/// `off_vercel`, then `env` (the deploy file's build variables and the project's own), which win over them; then, for
/// a framework with a prefix, the copies Vercel's builders make of the deploy's variables under it, made from what the
/// build would see on Vercel and never over a variable it has.
pub(crate) fn for_commands(
    request: &BuildRequest<'_>,
    fetched: Option<&Fetched>,
    spec: &DeploySpec,
    env: &[(String, String)],
) -> Vec<(String, String)> {
    let build = &spec.build;
    let own = |key: &str| env.iter().any(|(set, _)| set == key);
    let mut all: Vec<(String, String)> =
        vercel(request, fetched, spec).into_iter().filter(|(key, _)| !own(key)).collect();
    all.extend(env.iter().cloned());
    if let Some(prefix) = build.framework.as_deref().and_then(env_prefix) {
        let copies = prefixed(prefix, &all);
        all.extend(copies);
    }
    all.retain(|(key, _)| !(build.off_vercel && ON_VERCEL.contains(&key.as_str()) && !own(key)));
    all
}

/// The names of the project's variables alone: their values are secrets.
impl std::fmt::Debug for BuildRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuildRequest")
            .field("repo", &self.repo)
            .field("branch", &self.branch)
            .field("commit", &self.commit)
            .field("root", &self.root)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .field("deployment", &self.deployment)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "build_env_tests.rs"]
mod tests;
