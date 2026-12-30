use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;
use weft_adapter_fakes::FakePullRequests;
use weft_application::NewProject;
use weft_domain::{BuildEnd, ScreenshotToken, SmokeTest};
use weft_ports::DeploymentStore;
use weft_testkit::time_that_ran::Limit;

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

/// How long a comment may take to be asked for and written: far longer than on any busy machine.
const WRITTEN_WITHIN: Duration = Duration::from_secs(60);

/// Waits until `holds` says that what `look` sees is what `awaited` tells of; the test fails when it never comes.
async fn comes<T: std::fmt::Debug>(awaited: &str, look: impl Fn() -> T, holds: impl Fn(&T) -> bool) {
    let limit = Limit::of(WRITTEN_WITHIN);
    loop {
        // Judged before the look, so that one is taken after the limit however long this thread was held up.
        let last = limit.is_over();
        let seen = look();
        if holds(&seen) {
            return;
        }
        assert!(!last, "not in {WRITTEN_WITHIN:?}: {awaited}; seen last: {seen:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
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
    let says_picture = |comments: &Vec<String>| comments.iter().any(|comment| comment.contains(picture));
    let (asked, written) = (|| asked.load(Ordering::SeqCst), || written.load(Ordering::SeqCst));

    state.deployments().record_smoke(&shop.id, &preview.id, answered).await.unwrap();
    state.tell_pull_requests(&shop.id, "feature/login");
    comes("the first is asked for", asked, |asked| *asked == 1).await;

    state.deployments().record_smoke(&shop.id, &preview.id, drawn).await.unwrap();
    state.tell_pull_requests(&shop.id, "feature/login");
    comes("the second is written while the first waits", written, |written| *written == 1).await;
    assert!(says_picture(&pulls.comments(7)));

    first.add_permits(1);
    comes("the first is written last", written, |written| *written > 1).await;
    comes("the comment ends with the picture", || pulls.comments(7), says_picture).await;
    assert_eq!(pulls.comments(7).len(), 1);
}

/// `specs/tla/PreviewComment.tla`, `PreviewCommentMC.must-fail-earlier.cfg`: the newest push was skipped, and while GitHub
/// takes the comment that names the preview from before, that one is removed by somebody who asked before the push. The
/// newest deployment is as it was, so only a look at both sees it.
#[tokio::test]
async fn a_preview_from_before_removed_while_its_comment_is_written_leaves_no_address() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let pulls = Arc::new(FakePullRequests::default());
    pulls.open(&repo, 7, "feature/login");
    let (asked, first) = (Arc::new(AtomicUsize::new(0)), Arc::new(Semaphore::new(0)));
    let state = state().with_pull_requests(SlowOnce {
        unanswered: false,
        pulls: Arc::clone(&pulls),
        asked: Arc::clone(&asked),
        written: Arc::default(),
        first: Arc::clone(&first),
    });
    let shop = shop_of(&state, TeamId::first().as_str()).await;
    let mut made = Vec::new();
    for end in [BuildEnd::Ready, BuildEnd::Skipped("`true` exited 0".to_owned())] {
        let one = state.deployments().start(&shop, "feature/login", None).await.unwrap();
        state.deployments().finish(&shop.id, &one.id, end, Vec::new(), None, None).await.unwrap();
        made.push(one.id);
    }

    state.tell_pull_requests(&shop.id, "feature/login");
    comes("the comment is asked for", || asked.load(Ordering::SeqCst), |asked| *asked == 1).await;
    let removed = weft_domain::Removed { at: state.clock.now(), by: "ada".to_owned() };
    let gone =
        state.deployments.remove_branch(&shop.id, "feature/login", made.first(), removed).await.unwrap();
    assert_eq!(gone, made[..1]);
    first.add_permits(1);

    let no_preview = |on: &Vec<String>| on.iter().any(|comment| comment.contains("There is no preview"));
    comes("the comment says that there is no preview", || pulls.comments(7), no_preview).await;
    let on = pulls.comments(7);
    assert!(on.len() == 1 && !on[0].contains("http"), "{on:?}");
}

/// `specs/tla/PreviewComment.tla`: a build is under way when a push after it is skipped on another server, and it ends while
/// GitHub takes the comment that says there is no preview. The newest deployment is as it was, and nothing answered when
/// that comment was made, so only a look that also sees an earlier one start to answer puts it right.
#[tokio::test]
async fn a_preview_from_before_that_is_ready_while_its_comment_is_written_is_named() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let pulls = Arc::new(FakePullRequests::default());
    pulls.open(&repo, 7, "feature/login");
    let (asked, written, first) = (Arc::default(), Arc::default(), Arc::new(Semaphore::new(0)));
    let state = state().with_pull_requests(SlowOnce {
        unanswered: false,
        pulls: Arc::clone(&pulls),
        asked: Arc::clone(&asked),
        written: Arc::clone(&written),
        first: Arc::clone(&first),
    });
    let (asked, written) = (|| asked.load(Ordering::SeqCst), || written.load(Ordering::SeqCst));
    let shop = shop_of(&state, TeamId::first().as_str()).await;
    let slow = state.deployments().start(&shop, "feature/login", None).await.unwrap();
    let skipped = state.deployments().start(&shop, "feature/login", None).await.unwrap();
    let end = BuildEnd::Skipped("`true` exited 0".to_owned());
    state.deployments().finish(&shop.id, &skipped.id, end, Vec::new(), None, None).await.unwrap();
    let from_before = |on: &Vec<String>| {
        on.iter()
            .any(|comment| comment.contains("the preview is the one from before") && comment.contains("http"))
    };

    state.tell_pull_requests(&shop.id, "feature/login");
    comes("the skipped push's comment is asked for", asked, |asked| *asked == 1).await;

    state.deployments().finish(&shop.id, &slow.id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    state.tell_pull_requests(&shop.id, "feature/login");
    comes("the build's comment is written while the first waits", written, |written| *written == 1).await;
    assert!(from_before(&pulls.comments(7)), "{:?}", pulls.comments(7));

    first.add_permits(1);
    comes("the skipped push's comment is written last", written, |written| *written > 1).await;
    comes("the comment ends with the preview from before", || pulls.comments(7), from_before).await;
    assert_eq!(pulls.comments(7).len(), 1);
}
