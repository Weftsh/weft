//! `pull-request-comments.feature`: pull requests on a GitHub in memory, opened by the scenario and by GitHub's
//! signed deliveries, and the comment the control plane leaves on each.

use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use weft_domain::RepoRef;

use super::push::deliver_event;
use crate::world::{WEBHOOK_SECRET, Weft};

/// How long a comment, made on the side, may take to appear.
const PATIENCE: Duration = Duration::from_secs(10);

#[given(regex = r#"^pull request #(\d+) from "([^"]+)" is open on (\S+)$"#)]
fn a_pull_request_is_open(world: &mut Weft, number: u64, branch: String, repo: String) {
    let repo = RepoRef::parse(&repo).unwrap();
    world.pull_requests.as_ref().expect("the control plane is not running").open(&repo, number, &branch);
}

#[when(regex = r#"^pull request #(\d+) from (a fork's )?"([^"]+)" is opened on (\S+)$"#)]
async fn a_pull_request_is_opened(world: &mut Weft, number: u64, fork: String, branch: String, repo: String) {
    let head = if fork.is_empty() { repo.clone() } else { "someone/shop-fork".to_owned() };
    if fork.is_empty() {
        a_pull_request_is_open(world, number, branch.clone(), repo.clone());
    }
    let payload = serde_json::json!({
        "action": "opened",
        "number": number,
        "pull_request": { "head": { "ref": branch, "repo": { "full_name": head } } },
        "repository": { "full_name": repo },
    });
    deliver_event(world, "pull_request", payload, WEBHOOK_SECRET).await;
}

/// Waits for pull request `number`'s comments from Weft to satisfy `done`, and gives them.
pub(super) async fn comments_once(
    world: &Weft,
    number: u64,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let pulls = world.pull_requests.clone().expect("the control plane is not running");
    let since = Instant::now();
    loop {
        let comments: Vec<String> =
            pulls.comments(number).into_iter().filter(|c| c.contains("<!-- weft:preview")).collect();
        if done(&comments) || since.elapsed() > PATIENCE {
            return comments;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[then(regex = r#"^pull request #(\d+) has one comment from Weft saying "([^"]+)"$"#)]
async fn one_comment_saying(world: &mut Weft, number: u64, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
    let comments = comments_once(world, number, |c| c.len() == 1 && c[0].contains(&text)).await;
    assert!(comments.len() == 1 && comments[0].contains(&text), "#{number} has {comments:#?}");
}

#[then(regex = r#"^pull request #(\d+)'s comment from Weft does not say "([^"]+)"$"#)]
async fn comment_does_not_say(world: &mut Weft, number: u64, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
    let comments = comments_once(world, number, |c| c.len() == 1).await;
    assert!(comments.len() == 1 && !comments[0].contains(&text), "#{number} has {comments:#?}");
}

#[then(regex = r"^pull request #(\d+) has no comment from Weft$")]
async fn no_comment(world: &mut Weft, number: u64) {
    // Nothing is waited for to appear: the delivery was answered, and it said what it commented on.
    let (_, body) = world.delivery.clone().expect("nothing was delivered");
    assert!(body.contains(r#""commented":[]"#), "{body}");
    let pulls = world.pull_requests.clone().expect("the control plane is not running");
    assert!(pulls.comments(number).is_empty());
}
