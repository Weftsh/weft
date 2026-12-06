//! The comment on each pull request that says where its preview is (decision 0032), as the control plane
//! holds it: whichever adapter it was given behind one object-safe trait, who comments (the team's installation
//! of the GitHub App, else the operator's token, decision 0092), and the moments that update it (a push, a pull
//! request opened or pushed to, a build finishing). Each update runs on the side: a code host that is slow or
//! refuses changes nothing a deploy does, and is logged.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_application::{PreviewComments, PreviewNote};
use weft_contracts::url_of;
use weft_domain::{Project, ProjectId, RepoRef, RepoToken};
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

    fn holding_dyn(&self, token: &RepoToken) -> Arc<dyn CommentOnPullRequests>;
}

impl<T: PullRequests + 'static> CommentOnPullRequests for T {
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

    fn holding_dyn(&self, token: &RepoToken) -> Arc<dyn CommentOnPullRequests> {
        Arc::new(self.holding(token))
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

    fn holding(&self, token: &RepoToken) -> Self {
        Self(self.0.holding_dyn(token))
    }
}

impl<S: Stores> AppState<S> {
    /// Brings the comment on `branch`'s open pull requests up to date with its newest deployment, on the side.
    /// Nothing happens when no code host was given.
    pub(crate) fn tell_pull_requests(&self, project: &ProjectId, branch: &str) {
        if self.pull_requests.is_none() && self.app_pull_requests.is_none() {
            return;
        }
        let (state, project, branch) = (self.clone(), project.clone(), branch.to_owned());
        tokio::spawn(async move {
            let found = state.projects().by_id(&project).await;
            let outcome = match found {
                Ok(Some(project)) => match state.commenter(&project).await {
                    Some(held) => state.update_comment(held, &project, &branch).await,
                    None => return,
                },
                Ok(None) => return,
                Err(error) => Err(error.to_string()),
            };
            if let Err(error) = outcome {
                eprintln!("pull request comment for {project} {branch}: {error}");
            }
        });
    }

    /// Who comments on `project`'s pull requests: its team's own installation of the GitHub App, with a token for
    /// the repository alone, when it covers the repository (decision 0092); else the operator's token, when there is
    /// one. An installation GitHub will not give such a token for (one whose owner has not yet accepted the
    /// permission to write pull requests) is logged, and the operator's token comments in its place.
    async fn commenter(&self, project: &Project) -> Option<Held> {
        if let (Some(app), Some(host)) = (&self.weft_app, &self.app_pull_requests) {
            match app.apps().comment_token_for(&project.team, &project.repo).await {
                Ok(Some(token)) => return Some(Held(host.holding_dyn(&token))),
                Ok(None) => {}
                Err(error) => {
                    let then = if self.pull_requests.is_some() {
                        "with WEFT_GITHUB_TOKEN instead"
                    } else {
                        "nothing"
                    };
                    let why = crate::github_app::why_no_token(&error);
                    eprintln!(
                        "pull request comment for {} ({}): Weft's GitHub App could not give a token for it ({why}): \
                         commenting {then}",
                        project.name, project.repo
                    );
                }
            }
        }
        self.pull_requests.clone().map(Held)
    }

    async fn update_comment(&self, held: Held, project: &Project, branch: &str) -> Result<usize, String> {
        let list = self.deployments().list(&project.id).await.map_err(|e| e.to_string())?;
        let latest = list.revisions.iter().find(|r| r.branch == branch);
        let url = url_of(project, branch, false, &self.domains);
        let note = PreviewNote { project: &project.name, branch, url: &url, latest };
        PreviewComments { pull_requests: &held }.tell(&project.repo, &note).await.map_err(|e| e.to_string())
    }
}
