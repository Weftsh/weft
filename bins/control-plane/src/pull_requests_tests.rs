use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;
use weft_adapter_fakes::FakePullRequests;
use weft_application::NewProject;
use weft_domain::{BuildEnd, ScreenshotToken, SmokeTest};

use super::*;
use crate::http::tests::state;

async fn shop_of(state: &AppState<crate::state::InMemory>, team: &str) -> Project {
    let named = NewProject {
        name: "shop".to_owned(),
        repo: "acme/shop".to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    };
    state.projects().create(&TeamId::parse(team).unwrap(), &named).await.unwrap()
}

/// Anyone may sign up, and a stranger's team makes a project of the operator's repository: the operator's own token would
/// write their preview's link on its pull requests, and say which are open.
#[tokio::test]
async fn the_operators_token_does_nothing_for_a_team_that_only_names_the_repository() {
    let pulls = FakePullRequests::default();
    pulls.open(&RepoRef::parse("acme/shop").unwrap(), 7, "feature/login");
    let mut state = state().with_pull_requests(pulls);
    state.open_sign_up = true;
    let (ours, theirs) =
        (shop_of(&state, TeamId::first().as_str()).await, shop_of(&state, "team_gh_mallory").await);
    assert!(state.commenter(&theirs).await.is_none());
    assert_eq!(state.open_pull_request(std::slice::from_ref(&theirs), "feature/login").await, None);
    assert_eq!(state.open_pull_request(&[ours], "feature/login").await, Some(7));
    // Where nobody signs up on their own, the operator let every team in, and its token comments for each as before.
    state.open_sign_up = false;
    assert_eq!(state.open_pull_request(&[theirs], "feature/login").await, Some(7));
}

/// GitHub, slow to take the first comment it is asked to write.
struct SlowOnce {
    /// The first is written, and its answer lost on the way.
    unanswered: bool,
    pulls: Arc<FakePullRequests>,
    /// How many comments it was asked to write, and how many it has written.
    asked: Arc<AtomicUsize>,
    written: Arc<AtomicUsize>,
    /// The first is written when this opens.
    first: Arc<Semaphore>,
}

impl PullRequests for SlowOnce {
    async fn open_for(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        self.pulls.open_for(repo, branch).await
    }

    async fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        comment: &KeptComment,
    ) -> Result<(), PullRequestError> {
        let first = self.asked.fetch_add(1, Ordering::SeqCst) == 0;
        if first {
            self.first.acquire().await.unwrap().forget();
        }
        self.pulls.upsert_comment(repo, number, comment).await?;
        self.written.fetch_add(1, Ordering::SeqCst);
        if first && self.unanswered {
            return Err(PullRequestError::Unavailable("no answer in 15 s".to_owned()));
        }
        Ok(())
    }

    fn holding(&self, _: &RepoToken) -> Self {
        unreachable!("the operator's own token comments here")
    }
}

/// Waits until `so`, for five seconds at most: whether it came to be.
async fn comes(so: impl Fn() -> bool) -> bool {
    for _ in 0..500 {
        if so() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

/// `specs/tla/PreviewComment.tla`: what `GET /` answered and the picture are told in two reports, and GitHub is slower
/// to write the comment for the first than for the second.
#[tokio::test]
async fn a_comment_overtaken_by_the_next_report_still_ends_with_the_picture() {
    ends_with_the_picture(false).await;
}

/// A write that was not answered may have been carried out all the same, with the older words.
#[tokio::test]
async fn a_comment_overtaken_by_a_write_without_an_answer_still_ends_with_the_picture() {
    ends_with_the_picture(true).await;
}

async fn ends_with_the_picture(unanswered: bool) {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let pulls = Arc::new(FakePullRequests::default());
    pulls.open(&repo, 7, "feature/login");
    let (asked, written, first) = (Arc::default(), Arc::default(), Arc::new(Semaphore::new(0)));
    let state = state().with_pull_requests(SlowOnce {
        unanswered,
        pulls: Arc::clone(&pulls),
        asked: Arc::clone(&asked),
        written: Arc::clone(&written),
        first: Arc::clone(&first),
    });
    let shop = shop_of(&state, TeamId::first().as_str()).await;
    let preview = state.deployments().start(&shop, "feature/login", None).await.unwrap();
    state.deployments().finish(&shop.id, &preview.id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    let answered = SmokeTest { status: Some(200), millis: 312, note: None, screenshot: None };
    let picture = "0123456789abcdef0123456789abcdef";
    let drawn = SmokeTest { screenshot: Some(ScreenshotToken::parse(picture).unwrap()), ..answered.clone() };
    let says_picture = || pulls.comments(7).iter().any(|comment| comment.contains(picture));

    state.deployments().record_smoke(&shop.id, &preview.id, answered).await.unwrap();
    state.tell_pull_requests(&shop.id, "feature/login");
    assert!(comes(|| asked.load(Ordering::SeqCst) == 1).await, "the first is asked for");

    state.deployments().record_smoke(&shop.id, &preview.id, drawn).await.unwrap();
    state.tell_pull_requests(&shop.id, "feature/login");
    assert!(
        comes(|| written.load(Ordering::SeqCst) == 1).await,
        "the second is written while the first waits"
    );
    assert!(says_picture());

    first.add_permits(1);
    assert!(comes(|| written.load(Ordering::SeqCst) > 1).await, "the first is written last");
    assert!(comes(says_picture).await, "{:?}", pulls.comments(7));
    assert_eq!(pulls.comments(7).len(), 1);
}
