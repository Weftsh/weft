//! Pull requests on the code host, for the comment that says where a branch's preview is (decision 0032).

use std::future::Future;

use weft_domain::{KeptComment, RepoRef, RepoToken};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PullRequestError {
    #[error("the code host refused: {0}")]
    Refused(String),
    #[error("the code host is unavailable: {0}")]
    Unavailable(String),
}

/// The open pull requests of a repository, and this platform's one comment on each.
///
/// - `open_for` lists the numbers of the open pull requests whose head is `branch` of `repo` itself.
/// - `upsert_comment` leaves exactly one such comment on the pull request: it edits the first that `is_in` finds it
///   in, and adds a new one otherwise. Others' comments are untouched. It takes no text but a `KeptComment`'s, whose
///   words are Weft's own: nothing a server, a repository or a branch says is read as markup.
/// - `holding` is the same code host acting as whoever holds `token` (decision 0092): its comments are theirs,
///   and the comment it edits is the first its own that the code host lets them edit.
pub trait PullRequests: Send + Sync {
    fn open_for(
        &self,
        repo: &RepoRef,
        branch: &str,
    ) -> impl Future<Output = Result<Vec<u64>, PullRequestError>> + Send;

    fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        comment: &KeptComment,
    ) -> impl Future<Output = Result<(), PullRequestError>> + Send;

    #[must_use]
    fn holding(&self, token: &RepoToken) -> Self
    where
        Self: Sized;
}

/// A shared code host: what the control plane and a test can both hold.
impl<T: PullRequests> PullRequests for std::sync::Arc<T> {
    fn open_for(
        &self,
        repo: &RepoRef,
        branch: &str,
    ) -> impl Future<Output = Result<Vec<u64>, PullRequestError>> + Send {
        (**self).open_for(repo, branch)
    }

    fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        comment: &KeptComment,
    ) -> impl Future<Output = Result<(), PullRequestError>> + Send {
        (**self).upsert_comment(repo, number, comment)
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self::new((**self).holding(token))
    }
}
