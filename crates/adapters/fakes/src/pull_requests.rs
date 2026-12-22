//! A code host's pull requests in memory: tests open them, and read the comments left on them and who left each.
//! The platform comments as `weft`, or, through `holding`, as the token it was given, so a test can tell which
//! token wrote a comment.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use weft_domain::{KeptComment, RepoRef, RepoToken};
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

/// Who the platform comments as when it holds no token of anyone else's.
const WEFT: &str = "weft";

#[derive(Debug)]
pub struct FakePullRequests {
    pulls: Arc<Mutex<BTreeMap<u64, Pull>>>,
    /// Who this one comments as: `weft`, or the token it holds.
    holder: String,
}

impl Default for FakePullRequests {
    fn default() -> Self {
        Self { pulls: Arc::default(), holder: WEFT.to_owned() }
    }
}

impl FakePullRequests {
    /// Opens pull request `number` on `repo` from `branch` of the same repository.
    pub fn open(&self, repo: &RepoRef, number: u64, branch: &str) {
        let pull =
            Pull { repo: repo.to_string(), branch: branch.to_owned(), open: true, comments: Vec::new() };
        lock(&self.pulls).insert(number, pull);
    }

    pub fn close(&self, number: u64) {
        if let Some(pull) = lock(&self.pulls).get_mut(&number) {
            pull.open = false;
        }
    }

    /// Someone other than the platform comments.
    pub fn comment_as(&self, number: u64, who: &str, text: &str) {
        if let Some(pull) = lock(&self.pulls).get_mut(&number) {
            pull.comments.push((who.to_owned(), text.to_owned()));
        }
    }

    /// Every comment on pull request `number`, in order.
    pub fn comments(&self, number: u64) -> Vec<String> {
        self.comments_by(number).into_iter().map(|(_, text)| text).collect()
    }

    /// Every comment on pull request `number`, in order, with who wrote it: `weft`, someone a test named, or the
    /// token the platform held.
    pub fn comments_by(&self, number: u64) -> Vec<(String, String)> {
        lock(&self.pulls).get(&number).map(|pull| pull.comments.clone()).unwrap_or_default()
    }
}

impl PullRequests for FakePullRequests {
    async fn open_for(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        let repo = repo.to_string();
        Ok(lock(&self.pulls)
            .iter()
            .filter(|(_, pull)| pull.open && pull.repo.eq_ignore_ascii_case(&repo) && pull.branch == branch)
            .map(|(number, _)| *number)
            .collect())
    }

    async fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        comment: &KeptComment,
    ) -> Result<(), PullRequestError> {
        let mut pulls = lock(&self.pulls);
        let me = &self.holder;
        let pull = pulls
            .get_mut(&number)
            .filter(|pull| pull.repo.eq_ignore_ascii_case(&repo.to_string()))
            .ok_or_else(|| PullRequestError::Refused(format!("{repo} has no pull request #{number}")))?;
        match pull.comments.iter_mut().find(|(who, text)| who == me && comment.is_in(text)) {
            Some((_, text)) => comment.body().clone_into(text),
            None => pull.comments.push((me.clone(), comment.body().to_owned())),
        }
        Ok(())
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self { pulls: Arc::clone(&self.pulls), holder: token.reveal().to_owned() }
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

        fn authors(&self, number: u64) -> Vec<String> {
            self.comments_by(number).into_iter().map(|(who, _)| who).collect()
        }

        fn someone_else(&self) -> (RepoToken, String) {
            let token = RepoToken::new("ghs_someone", weft_domain::Timestamp::from_millis(1));
            (token, "ghs_someone".to_owned())
        }
    }

    weft_testkit::pull_requests_contract!((FakePullRequests::default(), ()));
}
