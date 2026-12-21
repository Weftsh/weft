//! `weft link`: ties a folder to a project (decision 0033), so `weft deploy`, `weft dev`, `weft logs` and the
//! other commands that take only a project can leave it out there. The link is `.weft/project.json` in the
//! folder, found from any folder below it, as git finds its repository.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use weft_contracts::{ApiError, ErrorCode, ProjectView};

use crate::client::{Client, segment};

const LINK: &str = ".weft/project.json";

#[derive(Debug, Serialize, Deserialize)]
struct Linked {
    project: String,
}

/// The folder a command runs in: the shell's `PWD`, or the process's own.
pub(crate) fn folder(env: &impl Fn(&str) -> Option<String>) -> PathBuf {
    env("PWD")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The project linked to `folder` or the nearest folder above it.
pub(crate) fn linked(folder: &Path) -> Option<String> {
    folder.ancestors().find_map(|dir| {
        let text = std::fs::read_to_string(dir.join(LINK)).ok()?;
        serde_json::from_str::<Linked>(&text).ok().map(|linked| linked.project)
    })
}

/// `project` when one was given, else the linked one; refused with what to do when there is neither.
pub(crate) fn project_or_linked(project: Option<String>, folder: &Path) -> Result<String, ApiError> {
    project.or_else(|| linked(folder)).ok_or_else(|| {
        ApiError::new(
            ErrorCode::InvalidInput,
            "which project? Name it, or run `weft link <project>` in this folder once so commands here know",
        )
    })
}

/// Links `folder` to `project`, or to the project whose repository is the folder's GitHub remote and whose
/// root directory is where the folder is in it. Says which.
pub(crate) fn link(
    client: &Client,
    folder: &Path,
    project: Option<String>,
) -> Result<(String, PathBuf), ApiError> {
    let chosen = match project {
        Some(name) => client.get::<ProjectView>(&format!("/v1/projects/{}", segment(&name)))?.name,
        None => from_remote(client, folder)?,
    };
    let path = folder.join(LINK);
    let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
        std::fs::write(&path, serde_json::to_string_pretty(&Linked { project: chosen.clone() })?)
    });
    written
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot write {}: {e}", path.display())))?;
    Ok((chosen, path))
}

fn from_remote(client: &Client, folder: &Path) -> Result<String, ApiError> {
    let refuse = |message: String| ApiError::new(ErrorCode::InvalidInput, message);
    // The URL as configured, not as a credential helper or `insteadOf` rewrite would fetch it: those put tokens
    // in the URL `git remote get-url` prints, which we never need for matching the project's repository.
    let url = git(folder, &["config", "--get", "remote.origin.url"])
        .or_else(|| git(folder, &["remote", "get-url", "origin"]))
        .ok_or_else(|| {
            refuse("this folder has no git remote `origin`: name the project, `weft link <project>`".into())
        })?;
    let repo = github_repo(&url)
        .ok_or_else(|| refuse(format!("`{url}` is not a GitHub repository: name the project")))?;
    let top = git(folder, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
    let within = top.and_then(|top| folder.strip_prefix(top).ok().map(|p| p.to_string_lossy().into_owned()));
    let projects: Vec<ProjectView> = client.get("/v1/projects")?;
    let of_repo: Vec<&ProjectView> = projects.iter().filter(|p| p.repo.eq_ignore_ascii_case(&repo)).collect();
    let within = within.unwrap_or_default();
    let here: Vec<&ProjectView> =
        of_repo.iter().copied().filter(|p| p.root_directory.clone().unwrap_or_default() == within).collect();
    match (here.as_slice(), of_repo.as_slice()) {
        ([one], _) | ([], [one]) => Ok(one.name.clone()),
        (_, []) => Err(refuse(format!(
            "no project deploys {repo}: make one with `weft projects create <name> --repo {repo}`"
        ))),
        _ => Err(refuse(format!(
            "several projects deploy {repo} ({}): name one, `weft link <project>`",
            of_repo.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
        ))),
    }
}

/// `owner/name` of a GitHub remote, over HTTPS or SSH (with or without a userinfo token in the URL).
fn github_repo(url: &str) -> Option<String> {
    let path = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .or_else(|| {
            // `https://x-access-token:…@github.com/owner/repo` (credential helpers, CI, managed auth).
            let https = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
            let host = https.find("@github.com/")?;
            Some(&https[host + "@github.com/".len()..])
        })?;
    let path = path.trim_end_matches('/').trim_end_matches(".git");
    (path.split('/').count() == 2).then(|| path.to_owned())
}

/// What a git command prints in `folder`, when it succeeds.
pub(crate) fn git(folder: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git").arg("-C").arg(folder).args(args).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_github_remote_over_https_or_ssh() {
        for url in [
            "https://github.com/acme/shop.git",
            "git@github.com:acme/shop.git",
            "ssh://git@github.com/acme/shop",
            "https://x-access-token:ghs_example@github.com/acme/shop.git",
            "https://oauth2:secret@github.com/acme/shop",
        ] {
            assert_eq!(github_repo(url).as_deref(), Some("acme/shop"), "{url}");
        }
        assert_eq!(github_repo("https://gitlab.com/acme/shop.git"), None);
        assert_eq!(github_repo("https://x-access-token:ghs_example@gitlab.com/acme/shop.git"), None);
    }
}
