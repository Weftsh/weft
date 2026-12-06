//! The `PullRequests` contract: `weft_testkit::pull_requests_contract!((host, guard))`, where `host` is the
//! adapter with a way to open pull requests and read their comments (`PullRequestHost`), as a test sets up
//! a code host. The same code host acts for whoever holds a token it is given (decision 0092).

use weft_domain::{RepoRef, RepoToken};
use weft_ports::PullRequests;

/// A code host a test can set up: pull requests opened and closed, comments by others, and every comment
/// read back in order, with who wrote it.
pub trait PullRequestHost: PullRequests + Sized {
    fn open(&self, repo: &RepoRef, number: u64, branch: &str);
    fn close(&self, number: u64);
    fn comment_as(&self, number: u64, who: &str, text: &str);
    fn comments(&self, number: u64) -> Vec<String>;
    fn authors(&self, number: u64) -> Vec<String>;
    /// A token the code host takes from someone other than whoever the adapter was made for, and who they are,
    /// as its comments say.
    fn someone_else(&self) -> (RepoToken, String);
}

const MARKER: &str = "<!-- weft:preview -->";

fn shop() -> RepoRef {
    RepoRef::parse("acme/shop").unwrap()
}

pub async fn lists_the_open_pull_requests_of_a_branch(host: &impl PullRequestHost) {
    host.open(&shop(), 1, "feature/x");
    host.open(&shop(), 2, "feature/x");
    host.open(&shop(), 3, "other");
    host.open(&RepoRef::parse("acme/blog").unwrap(), 4, "feature/x");
    host.close(2);
    assert_eq!(host.open_for(&shop(), "feature/x").await.unwrap(), [1]);
    assert!(host.open_for(&shop(), "nothing").await.unwrap().is_empty());
}

pub async fn adds_one_comment_and_edits_it_from_then_on(host: &impl PullRequestHost) {
    host.open(&shop(), 1, "feature/x");
    host.upsert_comment(&shop(), 1, MARKER, &format!("{MARKER}\nBuilding")).await.unwrap();
    host.upsert_comment(&shop(), 1, MARKER, &format!("{MARKER}\nReady")).await.unwrap();
    assert_eq!(host.comments(1), [format!("{MARKER}\nReady")]);
}

pub async fn leaves_everyone_elses_comments_alone(host: &impl PullRequestHost) {
    host.open(&shop(), 1, "feature/x");
    host.comment_as(1, "octocat", "Looks good");
    host.comment_as(1, "mallory", &format!("quoting the bot: {MARKER}"));
    host.upsert_comment(&shop(), 1, MARKER, &format!("{MARKER}\nReady")).await.unwrap();
    let comments = host.comments(1);
    assert_eq!(comments.len(), 3, "{comments:?}");
    assert_eq!(comments[..2], ["Looks good".to_owned(), format!("quoting the bot: {MARKER}")]);
}

pub async fn comments_as_whoever_holds_the_token_it_is_given(host: &impl PullRequestHost) {
    host.open(&shop(), 1, "feature/x");
    host.open(&shop(), 2, "feature/x");
    host.upsert_comment(&shop(), 2, MARKER, &format!("{MARKER}\nBuilding")).await.unwrap();
    let ours = host.authors(2);
    let (token, who) = host.someone_else();
    let held = host.holding(&token);
    assert_eq!(held.open_for(&shop(), "feature/x").await.unwrap(), [1, 2]);
    held.upsert_comment(&shop(), 1, MARKER, &format!("{MARKER}\nBuilding")).await.unwrap();
    held.upsert_comment(&shop(), 1, MARKER, &format!("{MARKER}\nReady")).await.unwrap();
    assert_eq!(host.comments(1), [format!("{MARKER}\nReady")]);
    assert_eq!(host.authors(1), std::slice::from_ref(&who));
    assert_ne!(ours, [who], "the adapter itself still comments as whoever it was made for");
}

#[macro_export]
macro_rules! pull_requests_contract {
    (async $make:expr, $run:path) => {
        mod pull_requests_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(pull_requests; async $make, $run;
                lists_the_open_pull_requests_of_a_branch,
                adds_one_comment_and_edits_it_from_then_on,
                leaves_everyone_elses_comments_alone,
                comments_as_whoever_holds_the_token_it_is_given);
        }
    };
    ($make:expr) => {
        mod pull_requests_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(pull_requests; sync $make;
                lists_the_open_pull_requests_of_a_branch,
                adds_one_comment_and_edits_it_from_then_on,
                leaves_everyone_elses_comments_alone,
                comments_as_whoever_holds_the_token_it_is_given);
        }
    };
}
