//! What GitHub says of a deploy and git does not (decision 0142): the repository's id, the login of the commit's
//! author and the pull request open from the pushed branch, which Vercel gives a deploy's build, Ignored Build Step and
//! running app (`VERCEL_GIT_REPO_ID`, `VERCEL_GIT_COMMIT_AUTHOR_LOGIN`, `VERCEL_GIT_PULL_REQUEST_ID`). A push says them;
//! a deploy made otherwise keeps what a push said of its commit.

use serde::{Deserialize, Serialize};

use crate::github::GitHubLogin;
use crate::revision::Revision;

/// GitHub's ids for a deploy, as a push said them, the login held to a login's shape (see the module).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Said")]
pub struct GitHubIds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repo: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pull_request: Option<u64>,
}

/// Ids as they were written down, held again as they are read back.
#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    repo: Option<u64>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    pull_request: Option<u64>,
}

impl From<Said> for GitHubIds {
    fn from(said: Said) -> Self {
        Self::new(said.repo, said.author.as_deref(), said.pull_request)
    }
}

impl GitHubIds {
    /// The repository's id, the commit's author's login when `author` has a login's shape, and the pull request.
    pub fn new(repo: Option<u64>, author: Option<&str>, pull_request: Option<u64>) -> Self {
        Self { repo, author: author.filter(|login| is_login(login)).map(ToOwned::to_owned), pull_request }
    }

    /// GitHub's id of the repository (`repository.id`).
    pub const fn repo(&self) -> Option<u64> {
        self.repo
    }

    /// The login of the commit's author, where GitHub knows the commit's email as an account's.
    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    /// The pull request open from the branch when it was pushed.
    pub const fn pull_request(&self) -> Option<u64> {
        self.pull_request
    }

    /// What a deploy of `commit` on `branch` that is not a push keeps (a change to a variable that deploys again, a
    /// deploy by hand): the ids of the branch's newest revision of that commit that has them; else, or with no
    /// commit, the repository's id alone, from the newest revision that has one; else none.
    pub fn kept(revisions: &[Revision], branch: &str, commit: Option<&str>) -> Option<Self> {
        let newest = |of: &dyn Fn(&Revision, &Self) -> bool| {
            revisions
                .iter()
                .filter_map(|r| Some((r, r.github.as_ref()?)))
                .filter(|(r, ids)| of(r, ids))
                .max_by_key(|(r, _)| r.created_at)
                .map(|(_, ids)| ids)
        };
        let same = commit.and_then(|commit| {
            newest(&|r: &Revision, _: &Self| r.branch == branch && r.commit.as_deref() == Some(commit))
        });
        if let Some(ids) = same {
            return Some(ids.clone());
        }
        let repo = newest(&|_: &Revision, ids: &Self| ids.repo.is_some())?.repo;
        Some(Self { repo, author: None, pull_request: None })
    }
}

/// Whether `text` is a GitHub login as GitHub gives one ([`GitHubLogin`]'s rules, with nothing it would trim), or an
/// App's, with GitHub's `[bot]` after it.
fn is_login(text: &str) -> bool {
    let name = text.strip_suffix("[bot]").unwrap_or(text);
    GitHubLogin::parse(name).is_ok_and(|login| login.as_str().eq_ignore_ascii_case(name))
}

#[cfg(test)]
#[path = "github_ids_tests.rs"]
mod tests;
