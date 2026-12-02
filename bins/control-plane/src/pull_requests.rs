//! The comment on each pull request that says where its preview is (decision 0032), as the control plane
//! holds it: whichever adapter it was given behind one object-safe trait, and the moments that update it (a
//! push, a pull request opened or pushed to, a build finishing). Each update runs on the side: a code host
//! that is slow or refuses changes nothing a deploy does, and is logged.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_application::{PreviewComments, PreviewNote};
use weft_contracts::url_of;
use weft_domain::{Project, ProjectId, RepoRef};
use weft_ports::{PullRequestError, PullRequests};

use crate::state::{AppState, Stores};

type Boxed<'a, T> = Pin<Box<dyn Future<Output = Result<T, PullRequestError>> + Send + 'a>>;

pub(crate) trait CommentOnPullRequests: Send + Sync {
    fn open_for_boxed<'a>(&'a self, repo: &'a RepoRef, branch: &'a str) -> Boxed<'a, Vec<u64>>;

    fn upsert_boxed<'a>(
        &'a self,
        repo: &'a RepoRef,
        number: u64,
        marker: &'a str,
        body: &'a str,
    ) -> Boxed<'a, ()>;
}

impl<T: PullRequests> CommentOnPullRequests for T {
    fn open_for_boxed<'a>(&'a self, repo: &'a RepoRef, branch: &'a str) -> Boxed<'a, Vec<u64>> {
        Box::pin(self.open_for(repo, branch))
    }

    fn upsert_boxed<'a>(
        &'a self,
        repo: &'a RepoRef,
        number: u64,
        marker: &'a str,
        body: &'a str,
    ) -> Boxed<'a, ()> {
        Box::pin(self.upsert_comment(repo, number, marker, body))
    }
}

/// The held adapter as a `PullRequests` again, for the use case.
struct Held(Arc<dyn CommentOnPullRequests>);

impl PullRequests for Held {
    async fn open_for(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        self.0.open_for_boxed(repo, branch).await
    }

    async fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        marker: &str,
        body: &str,
    ) -> Result<(), PullRequestError> {
        self.0.upsert_boxed(repo, number, marker, body).await
    }
}

impl<S: Stores> AppState<S> {
    /// Brings the comment on `branch`'s open pull requests up to date with its newest deployment, on the side.
    /// Nothing happens when no code host was given.
    pub(crate) fn tell_pull_requests(&self, project: &ProjectId, branch: &str) {
        let Some(pull_requests) = self.pull_requests.clone() else { return };
        let (state, project, branch) = (self.clone(), project.clone(), branch.to_owned());
        tokio::spawn(async move {
            let found =
                state.projects().list(&state.team).await.map(|all| all.into_iter().find(|p| p.id == project));
            let outcome = match found {
                Ok(Some(project)) => state.update_comment(Held(pull_requests), &project, &branch).await,
                Ok(None) => return,
                Err(error) => Err(error.to_string()),
            };
            if let Err(error) = outcome {
                eprintln!("pull request comment for {project} {branch}: {error}");
            }
        });
    }

    async fn update_comment(&self, held: Held, project: &Project, branch: &str) -> Result<usize, String> {
        let list = self.deployments().list(&project.id).await.map_err(|e| e.to_string())?;
        let latest = list.revisions.iter().find(|r| r.branch == branch);
        let url = url_of(project, branch, false, &self.domains);
        let note = PreviewNote { project: &project.name, branch, url: &url, latest };
        PreviewComments { pull_requests: &held }.tell(&project.repo, &note).await.map_err(|e| e.to_string())
    }
}
