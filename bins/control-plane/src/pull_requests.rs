//! The comment on each pull request that says where its preview is (decision 0032), as the control plane
//! holds it: whichever adapter it was given behind one object-safe trait, who comments (the team's installation
//! of the GitHub App, else the operator's token, decision 0092), and the moments that update it (a push, a pull
//! request opened or pushed to, a build finishing). Each update runs on the side: a code host that is slow or
//! refuses changes nothing a deploy does, and is logged.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Once};

use weft_application::{PreviewComments, PreviewNote};
use weft_contracts::url_of;
use weft_domain::{KeptComment, Project, ProjectId, RepoRef, RepoToken, Revision, RevisionStatus, TeamId};
use weft_ports::{PullRequestError, PullRequests};

use crate::state::{AppState, Stores};

/// How long a push waits to hear which pull request is open from its branch.
const PULL_REQUEST_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

type Boxed<'a, T> = Pin<Box<dyn Future<Output = Result<T, PullRequestError>> + Send + 'a>>;

pub(crate) trait CommentOnPullRequests: Send + Sync {
    fn open_for_boxed<'a>(&'a self, repo: &'a RepoRef, branch: &'a str) -> Boxed<'a, Vec<u64>>;

    fn upsert_boxed<'a>(&'a self, repo: &'a RepoRef, number: u64, comment: &'a KeptComment) -> Boxed<'a, ()>;

    fn holding_dyn(&self, token: &RepoToken) -> Arc<dyn CommentOnPullRequests>;
}

impl<T: PullRequests + 'static> CommentOnPullRequests for T {
    fn open_for_boxed<'a>(&'a self, repo: &'a RepoRef, branch: &'a str) -> Boxed<'a, Vec<u64>> {
        Box::pin(self.open_for(repo, branch))
    }

    fn upsert_boxed<'a>(&'a self, repo: &'a RepoRef, number: u64, comment: &'a KeptComment) -> Boxed<'a, ()> {
        Box::pin(self.upsert_comment(repo, number, comment))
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
        comment: &KeptComment,
    ) -> Result<(), PullRequestError> {
        self.0.upsert_boxed(repo, number, comment).await
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self(self.0.holding_dyn(token))
    }
}

/// The operator's own token (`WEFT_GITHUB_TOKEN`), which writes wherever its owner may. A project's repository is
/// only a name its team typed, so the token speaks for the teams its operator answers for and no other: every team
/// where nobody signs up on their own, and the first alone where anyone may (decision 0092). There is no other way to
/// it.
#[derive(Clone)]
pub(crate) struct OperatorsToken(Arc<dyn CommentOnPullRequests>);

impl OperatorsToken {
    pub(crate) fn new(pull_requests: impl PullRequests + 'static) -> Self {
        Self(Arc::new(pull_requests))
    }

    fn speaking_for(&self, team: &TeamId, open_sign_up: bool) -> Option<Held> {
        (!open_sign_up || *team == TeamId::first()).then(|| Held(Arc::clone(&self.0)))
    }
}

/// What a branch's comment goes by (`kept` in `specs/tla/PreviewComment.tla`).
#[derive(PartialEq, Eq)]
struct Stands {
    /// The branch's newest deployment.
    latest: Option<Revision>,
    /// Where that one was skipped, the one before it that answers for the branch still: no other comment speaks of it.
    before: Option<Revision>,
}

impl<S: Stores> AppState<S> {
    /// Brings the comment on `branch`'s open pull requests up to date with its deployments, on the side.
    /// Nothing happens when no code host was given.
    pub(crate) fn tell_pull_requests(&self, project: &ProjectId, branch: &str) {
        if self.pull_requests.is_none() && self.app_pull_requests.is_none() {
            return;
        }
        let (state, project, branch) = (self.clone(), project.clone(), branch.to_owned());
        crate::loops::aside(async move {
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
                tracing::error!(%project, branch, %error, "a pull request's comment was not brought up to date");
            }
        });
    }

    /// Who comments on `project`'s pull requests: its team's own installation of the GitHub App, with a token for the
    /// repository alone, when it covers the repository (decision 0092); else the operator's token, when there is one
    /// and it speaks for the team. An installation GitHub will not give such a token for (one whose owner has not yet
    /// accepted the permission to write pull requests) is logged, and the operator's token comments in its place.
    async fn commenter(&self, project: &Project) -> Option<Held> {
        let operators =
            self.pull_requests.as_ref().and_then(|o| o.speaking_for(&project.team, self.open_sign_up));
        if let (Some(app), Some(host)) = (&self.weft_app, &self.app_pull_requests) {
            match app.apps().comment_token_for(&project.team, &project.repo).await {
                Ok(Some(token)) => return Some(Held(host.holding_dyn(&token))),
                Ok(None) => {}
                Err(error) => {
                    let then = if operators.is_some() { "with WEFT_GITHUB_TOKEN instead" } else { "nothing" };
                    let why = crate::github_app::why_no_token(&error);
                    tracing::warn!(
                        name = %project.name,
                        repo = %project.repo,
                        error = %why,
                        commenting = then,
                        "Weft's GitHub App could not give a token for a pull request's comment"
                    );
                }
            }
        }
        if operators.is_none() && self.pull_requests.is_some() {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    name = %project.name,
                    repo = %project.repo,
                    "a pull request's comment was not written: WEFT_GITHUB_TOKEN comments for the first team alone where \
                     anyone may sign up; other teams install Weft's GitHub App (said once)"
                );
            });
        }
        operators
    }

    /// The pull request open from `branch` of the repository `projects` are on, as GitHub lists them to the first of
    /// their commenters that answers (decision 0142): the newest, when several are open from it to different bases.
    /// `None` when no code host was given, none is open, or none answers within five seconds, which is logged: a push
    /// deploys all the same, its pull request unsaid, and GitHub waits ten seconds for a webhook's answer.
    pub(crate) async fn open_pull_request(&self, projects: &[Project], branch: &str) -> Option<u64> {
        if self.pull_requests.is_none() && self.app_pull_requests.is_none() {
            return None;
        }
        let ask = async {
            for project in projects {
                let Some(held) = self.commenter(project).await else { continue };
                match held.open_for(&project.repo, branch).await {
                    Ok(open) => return open.into_iter().max(),
                    Err(error) => {
                        tracing::warn!(repo = %project.repo, branch, %error, "open pull requests were not read");
                    }
                }
            }
            None
        };
        tokio::time::timeout(PULL_REQUEST_WAIT, ask).await.unwrap_or_else(|_| {
            tracing::warn!(
                branch,
                seconds = PULL_REQUEST_WAIT.as_secs(),
                "open pull requests were not read: GitHub did not answer in time"
            );
            None
        })
    }

    /// Writes the comment, and again for as long as what it goes by has changed meanwhile: nothing orders those who write
    /// it, in this control plane or another, and GitHub may take the older words last. Whoever writes last sees that
    /// they are old, so there is no number of times at which it stops (`specs/tla/PreviewComment.tla`).
    async fn update_comment(&self, held: Held, project: &Project, branch: &str) -> Result<(), String> {
        // A private project's preview has no public address to link to (decision 0167).
        let url = (!project.access.private).then(|| url_of(project, branch, false, &self.domains));
        let mut stands = self.stands(&project.id, branch).await?;
        loop {
            let note = PreviewNote {
                id: &project.id,
                project: &project.name,
                branch,
                url: url.as_deref(),
                latest: stands.latest.as_ref(),
                before: stands.before.as_ref(),
            };
            let told = PreviewComments { pull_requests: &held }.tell(&project.repo, &note).await;
            // Also when it failed: what GitHub did not answer it may have written all the same.
            let now = self.stands(&project.id, branch).await?;
            if now == stands {
                return told.map(|_| ()).map_err(|e| e.to_string());
            }
            stands = now;
        }
    }

    /// What the comment of `branch` goes by, all of it in one read.
    async fn stands(&self, project: &ProjectId, branch: &str) -> Result<Stands, String> {
        let list = self.deployments().list(project).await.map_err(|e| e.to_string())?;
        let mut own = list.revisions.into_iter().filter(|r| r.branch == branch && r.promoted_from.is_none());
        let latest = own.next();
        let skipped = latest.as_ref().is_some_and(|r| r.status == RevisionStatus::Skipped);
        let before = if skipped { own.find(Revision::answers_for_its_branch) } else { None };
        Ok(Stands { latest, before })
    }
}

#[cfg(test)]
#[path = "pull_requests_tests.rs"]
mod tests;
