//! A code host's pull requests in memory: tests open them, and read the comments left on them.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::RepoRef;
use weft_ports::{PullRequestError, PullRequests};

use crate::lock;

#[derive(Debug, Clone)]
struct Pull {
    repo: String,
    branch: String,
    open: bool,
    /// Every comment on it, in order: (whose, text).
    comments: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct FakePullRequests(Mutex<BTreeMap<u64, Pull>>);

impl FakePullRequests {
    /// Opens pull request `number` on `repo` from `branch` of the same repository.
    pub fn open(&self, repo: &RepoRef, number: u64, branch: &str) {
        let pull =
            Pull { repo: repo.to_string(), branch: branch.to_owned(), open: true, comments: Vec::new() };
        lock(&self.0).insert(number, pull);
    }

    pub fn close(&self, number: u64) {
        if let Some(pull) = lock(&self.0).get_mut(&number) {
            pull.open = false;
        }
    }

    /// Someone other than the platform comments.
    pub fn comment_as(&self, number: u64, who: &str, text: &str) {
        if let Some(pull) = lock(&self.0).get_mut(&number) {
            pull.comments.push((who.to_owned(), text.to_owned()));
        }
    }

    /// Every comment on pull request `number`, in order.
    pub fn comments(&self, number: u64) -> Vec<String> {
        lock(&self.0)
            .get(&number)
            .map(|pull| pull.comments.iter().map(|(_, text)| text.clone()).collect())
            .unwrap_or_default()
    }
}

impl PullRequests for FakePullRequests {
    async fn open_for(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        let repo = repo.to_string();
        Ok(lock(&self.0)
            .iter()
            .filter(|(_, pull)| pull.open && pull.repo.eq_ignore_ascii_case(&repo) && pull.branch == branch)
            .map(|(number, _)| *number)
            .collect())
    }

    async fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        marker: &str,
        body: &str,
    ) -> Result<(), PullRequestError> {
        let mut pulls = lock(&self.0);
        let pull = pulls
            .get_mut(&number)
            .filter(|pull| pull.repo.eq_ignore_ascii_case(&repo.to_string()))
            .ok_or_else(|| PullRequestError::Refused(format!("{repo} has no pull request #{number}")))?;
        match pull.comments.iter_mut().find(|(who, text)| who == "weft" && text.contains(marker)) {
            Some((_, text)) => body.clone_into(text),
            None => pull.comments.push(("weft".to_owned(), body.to_owned())),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::pull_requests::PullRequestHost;

    use super::*;

    impl PullRequestHost for FakePullRequests {
        fn open(&self, repo: &RepoRef, number: u64, branch: &str) {
            Self::open(self, repo, number, branch);
        }

        fn close(&self, number: u64) {
            Self::close(self, number);
        }

        fn comment_as(&self, number: u64, who: &str, text: &str) {
            Self::comment_as(self, number, who, text);
        }

        fn comments(&self, number: u64) -> Vec<String> {
            Self::comments(self, number)
        }
    }

    weft_testkit::pull_requests_contract!((FakePullRequests::default(), ()));
}
