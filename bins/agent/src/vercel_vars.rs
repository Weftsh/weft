//! The variables Vercel gives a deployment's running app (decision 0139): `VERCEL`, `VERCEL_ENV`, its URLs, its ids
//! and its git facts, but not `CI`. They are kept beside the build when it is built, from what the claim and the fetch
//! said, and apart from the project's own variables: none of them is a secret, so no log hides their values, where
//! every log hides the project's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weft_application::Deployment;
use weft_contracts::Work;
use weft_domain::{DeploySpec, RepoRef, VercelEnv};

use crate::archive::Made;

/// What `work`'s app, built as `spec`, is told, its build having been `made` from a commit: nothing for a run, a repository
/// that will not read, or an image's app, which is not one made for Vercel and sees the project's variables alone, as
/// its build does (decision 0138).
pub(crate) fn of_build(work: &Work, spec: &DeploySpec, made: &Made) -> Vec<(String, String)> {
    let Work::Build { project, revision, repo, branch, production, urls, github, .. } = work else {
        return Vec::new();
    };
    if spec.image.is_some() {
        return Vec::new();
    }
    let Ok(repo) = RepoRef::parse(repo) else { return Vec::new() };
    VercelEnv {
        production: *production,
        project,
        deployment: revision,
        repo: &repo,
        branch,
        commit: made.commit.as_deref(),
        note: made.note.as_ref(),
        github: github.as_deref(),
        urls: urls.as_deref(),
    }
    .run()
}

/// Which deploy `work` builds and where it is reached, for what its build and its `ignoreCommand` are told.
pub(crate) fn deployment(work: &Work) -> Deployment<'_> {
    match work {
        Work::Build { project, revision, urls, previous, github, .. } => Deployment {
            project,
            revision,
            urls: urls.as_deref(),
            previous: previous.as_deref(),
            github: github.as_deref(),
        },
        Work::Run { .. } => Deployment::default(),
    }
}

/// Keeps `vars` for the processes of `revision`, written whole or not at all.
pub(crate) fn keep(
    data_dir: &Path,
    project: &str,
    revision: &str,
    vars: &[(String, String)],
) -> Result<(), String> {
    let path = file(data_dir, project, revision);
    let temp = path.with_extension("json.tmp");
    let vars: BTreeMap<&str, &str> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let written = serde_json::to_vec(&vars)
        .map_err(std::io::Error::other)
        .and_then(|json| std::fs::write(&temp, json))
        .and_then(|()| std::fs::rename(&temp, &path));
    written.map_err(|e| format!("cannot keep the deployment's Vercel variables: {e}"))
}

/// `env`, the revision's own variables, with Vercel's beneath them: a name the project set keeps its value, as in
/// its build (decision 0138). A revision built by an agent from before decision 0139 has none.
pub(crate) fn under(data_dir: &Path, project: &str, revision: &str, env: &mut BTreeMap<String, String>) {
    let kept: BTreeMap<String, String> = std::fs::read(file(data_dir, project, revision))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for (key, value) in kept {
        env.entry(key).or_insert(value);
    }
}

fn file(data_dir: &Path, project: &str, revision: &str) -> PathBuf {
    data_dir.join("builds").join(project).join(format!("{revision}.vercel.json"))
}

#[cfg(test)]
#[path = "vercel_vars_tests.rs"]
mod tests;
