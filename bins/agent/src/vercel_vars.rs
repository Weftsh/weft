//! The variables Vercel gives a deployment's running app (decision 0139): `VERCEL`, `VERCEL_ENV`, its URLs, its ids
//! and its git facts, but not `CI`; and those its config file names for it (`vercel.json`'s top-level `env`, decision
//! 0144), over them. They are kept beside the build when it is built, from what the claim, the fetch and the config
//! said, and apart from the project's own variables: they are none of the project's secrets, which every log hides,
//! and the config's are in its repository for anyone who reads it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weft_application::Deployment;
use weft_contracts::Work;
use weft_domain::{CommitNote, DeploySpec, RepoRef, VercelEnv, related_projects};

use crate::archive::Made;

/// What `work`'s app, built as `spec`, is told, its build having been `made` from a commit: the variables its config
/// file names, over Vercel's. Nothing for a run; and none of Vercel's for a repository that will not read, or an image's
/// app, which is not one made for Vercel and sees no more than its build does (decision 0138).
pub(crate) fn of_build(work: &Work, spec: &DeploySpec, made: &Made) -> Vec<(String, String)> {
    let Work::Build { project, revision, repo, branch, production, urls, github, related, .. } = work else {
        return Vec::new();
    };
    let related = related.as_deref().and_then(|known| related_projects(&spec.related_projects, known));
    let vercel = match RepoRef::parse(repo) {
        Ok(repo) if spec.image.is_none() => VercelEnv {
            production: *production,
            project,
            deployment: revision,
            repo: &repo,
            branch,
            commit: made.commit.as_deref(),
            note: made.note.as_ref(),
            github: github.as_deref(),
            urls: urls.as_deref(),
            related: related.as_ref().map(|related| related.var.as_str()),
        }
        .run(),
        _ => Vec::new(),
    };
    let mut vars: Vec<(String, String)> =
        vercel.into_iter().filter(|(key, _)| !spec.env.contains_key(key)).collect();
    vars.extend(spec.env.iter().map(|(key, value)| (key.clone(), value.clone())));
    vars
}

/// Which deploy `work` builds and where it is reached, for what its build and its `ignoreCommand` are told.
pub(crate) fn deployment(work: &Work) -> Deployment<'_> {
    match work {
        Work::Build { project, revision, urls, previous, github, related, .. } => Deployment {
            project,
            revision,
            urls: urls.as_deref(),
            previous: previous.as_deref(),
            github: github.as_deref(),
            related: related.as_deref(),
        },
        Work::Run { .. } | Work::Unknown => Deployment::default(),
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

/// What `revision`'s build was made from, as its app is told: nothing where it is told nothing of it.
pub(crate) fn made(data_dir: &Path, project: &str, revision: &str) -> Made {
    let mut told = BTreeMap::new();
    under(data_dir, project, revision, &mut told);
    let said = |name: &str| told.get(name).map(String::as_str).unwrap_or_default();
    let note = CommitNote::new(said("VERCEL_GIT_COMMIT_MESSAGE"), said("VERCEL_GIT_COMMIT_AUTHOR_NAME"));
    let says_anything = !note.message().is_empty() || !note.author().is_empty();
    Made { commit: told.get("VERCEL_GIT_COMMIT_SHA").cloned(), note: says_anything.then_some(note) }
}

fn file(data_dir: &Path, project: &str, revision: &str) -> PathBuf {
    data_dir.join("builds").join(project).join(format!("{revision}.vercel.json"))
}

#[cfg(test)]
#[path = "vercel_vars_tests.rs"]
mod tests;
