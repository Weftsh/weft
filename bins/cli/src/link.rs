//! `weft link`: ties a folder to a project (decision 0033), so `weft deploy`, `weft dev`, `weft logs` and the
//! other commands that take only a project can leave it out there. The link is `.weft/project.json` in the
//! folder, found from any folder below it, as git finds its repository.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use weft_contracts::{ApiError, ErrorCode, ProjectView};

use crate::client::{Client, segment};
use crate::git::printed;
use crate::whole;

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
    let path = keep(folder, &chosen)?;
    Ok((chosen, path))
}

/// Writes the link of `folder` to `project`; the file it is in. A repository can commit `.weft`, or the file in it, as a
/// link to anywhere on the machine of whoever clones it: neither is written through.
fn keep(folder: &Path, project: &str) -> Result<PathBuf, ApiError> {
    let path = folder.join(LINK);
    let dir = path.parent().unwrap_or(folder);
    if std::fs::symlink_metadata(dir).is_ok_and(|found| found.is_symlink()) {
        let message = format!("{} is a link to another folder: remove it, then link this one", dir.display());
        return Err(ApiError::new(ErrorCode::InvalidInput, message));
    }
    let written = std::fs::create_dir_all(dir).and_then(|()| {
        let json = serde_json::to_vec_pretty(&Linked { project: project.to_owned() })?;
        whole::write(&path, whole::SHARED, &json)
    });
    written
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot write {}: {e}", path.display())))?;
    Ok(path)
}

fn from_remote(client: &Client, folder: &Path) -> Result<String, ApiError> {
    let refuse = |message: String| ApiError::new(ErrorCode::InvalidInput, message);
    // The URL as configured, not as a credential helper or `insteadOf` rewrite would fetch it: those put tokens
    // in the URL `git remote get-url` prints, which we never need for matching the project's repository.
    let url = printed(folder, &["config", "--get", "remote.origin.url"])
        .or_else(|| printed(folder, &["remote", "get-url", "origin"]))
        .ok_or_else(|| {
            refuse("this folder has no git remote `origin`: name the project, `weft link <project>`".into())
        })?;
    let repo = github_repo(&url)
        .ok_or_else(|| refuse(format!("`{url}` is not a GitHub repository: name the project")))?;
    let projects: Vec<ProjectView> = client.get("/v1/projects")?;
    let of_repo: Vec<&ProjectView> = projects.iter().filter(|p| p.repo.eq_ignore_ascii_case(&repo)).collect();
    let at = |within: &String| -> Vec<&ProjectView> {
        of_repo
            .iter()
            .copied()
            .filter(|p| p.root_directory.as_deref().unwrap_or_default() == within)
            .collect()
    };
    let here = names_in_checkout(folder).iter().map(at).find(|found| !found.is_empty()).unwrap_or_default();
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

/// What a project's root directory may call `folder`, the likeliest first. A repository can hold a link to an app's
/// folder and a project be named by it, so first comes the way `folder` leads there from the checkout's top, wherever
/// that is reached from; then git's own word for the folder, which has no links in it.
fn names_in_checkout(folder: &Path) -> Vec<String> {
    let top = printed(folder, &["rev-parse", "--show-toplevel"])
        .and_then(|top| Path::new(&top).canonicalize().ok());
    let is_top = |dir: &&Path| top.is_some() && dir.canonicalize().ok() == top;
    let walked = folder.ancestors().filter(is_top).last().and_then(|top| folder.strip_prefix(top).ok());
    let real = printed(folder, &["rev-parse", "--show-prefix"]).unwrap_or_default();
    let walked = walked.map(|within| within.to_string_lossy().into_owned());
    walked.into_iter().chain([real.trim_end_matches('/').to_owned()]).collect()
}

/// `owner/name` of a GitHub remote, over HTTPS or SSH (including HTTPS with a userinfo token, as CI and
/// `url.*.insteadOf` often rewrite `https://github.com/` to `https://x-access-token:…@github.com/`).
fn github_repo(url: &str) -> Option<String> {
    let path = if let Some(path) = url.strip_prefix("https://github.com/") {
        path
    } else if let Some(rest) = url.strip_prefix("https://") {
        // https://user:token@github.com/owner/name(.git)
        let host_path = rest.split_once('@').map_or(rest, |(_, after)| after);
        host_path.strip_prefix("github.com/")?
    } else {
        url.strip_prefix("git@github.com:").or_else(|| url.strip_prefix("ssh://git@github.com/"))?
    };
    let path = path.trim_end_matches('/').trim_end_matches(".git");
    (path.split('/').count() == 2).then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[cfg(unix)]
    #[test]
    fn writes_to_nothing_a_committed_link_leads_to() {
        use std::os::unix::fs::symlink;
        let home = TempDir::new("link-home");
        let theirs = home.path().join("project.json");
        std::fs::write(&theirs, "kept").unwrap();
        let (file, dir) = (TempDir::new("link-file"), TempDir::new("link-folder"));
        std::fs::create_dir(file.path().join(".weft")).unwrap();
        symlink(&theirs, file.path().join(LINK)).unwrap();
        symlink(home.path(), dir.path().join(".weft")).unwrap();
        keep(file.path(), "shop").unwrap();
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "kept", "through .weft/project.json");
        assert_eq!(linked(file.path()).as_deref(), Some("shop"));
        let refused = keep(dir.path(), "shop").expect_err("`.weft` leads out of the folder");
        assert!(refused.message.contains("is a link"), "{}", refused.message);
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "kept", "through .weft");
    }

    #[test]
    fn reads_a_github_remote_over_https_or_ssh() {
        for url in [
            "https://github.com/acme/shop.git",
            "https://x-access-token:ghs_example@github.com/acme/shop.git",
            "https://oauth2:secret@github.com/acme/shop",
            "git@github.com:acme/shop.git",
            "ssh://git@github.com/acme/shop",
        ] {
            assert_eq!(github_repo(url).as_deref(), Some("acme/shop"), "{url}");
        }
        assert_eq!(github_repo("https://gitlab.com/acme/shop.git"), None);
        assert_eq!(github_repo("https://x-access-token:ghs_example@gitlab.com/acme/shop.git"), None);
    }
}
