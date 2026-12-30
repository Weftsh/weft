//! The adapter against a stand-in for GitHub's pull request and comment endpoints, answering as GitHub's
//! documentation says: only the token's own comments can be edited. No test reaches the real GitHub.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, patch};
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_testkit::closing::Closing;
use weft_testkit::pull_requests::PullRequestHost;

use super::*;

const TOKEN: &str = "github_pat_for-weft";
/// Who the token is, as GitHub would say.
const BOT: &str = "weft-bot";
/// A token Weft's GitHub App was given for one repository, and who GitHub says writes with it.
const APP_TOKEN: &str = "ghs_installation-token";
const APP_BOT: &str = "weft[bot]";

#[derive(Debug, Default)]
struct Hub {
    /// Pull requests by number: (repository, head branch, open).
    pulls: BTreeMap<u64, (String, String, bool)>,
    /// Comments by id: (pull request, author, body).
    comments: BTreeMap<u64, (u64, String, String)>,
}

type Shared = Arc<Mutex<Hub>>;

/// Who the request's token is, or 401: GitHub reads public pull requests for anyone, but this stand-in holds
/// every call to a token.
fn allowed(headers: &HeaderMap) -> Result<&'static str, StatusCode> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok());
    match bearer {
        _ if headers.get("user-agent").is_none() => Err(StatusCode::UNAUTHORIZED),
        Some(bearer) if bearer == format!("Bearer {TOKEN}") => Ok(BOT),
        Some(bearer) if bearer == format!("Bearer {APP_TOKEN}") => Ok(APP_BOT),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

async fn pulls(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    let repo = format!("{owner}/{name}");
    let head = query.get("head").cloned().unwrap_or_default();
    let hub = hub.lock().unwrap();
    let open: Vec<Value> = hub
        .pulls
        .iter()
        .filter(|(_, (r, branch, open))| *open && *r == repo && format!("{owner}:{branch}") == head)
        .map(|(number, _)| json!({ "number": number, "state": "open" }))
        .collect();
    Ok(Json(Value::Array(open)))
}

async fn comments(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((_, _, number)): Path<(String, String, u64)>,
    Query(query): Query<BTreeMap<String, usize>>,
) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    let hub = hub.lock().unwrap();
    // As GitHub does: 30 a page where none is asked for, 100 at most.
    let per_page = query.get("per_page").copied().unwrap_or(30).min(100);
    let page = query.get("page").copied().unwrap_or(1);
    let on: Vec<Value> = hub
        .comments
        .iter()
        .filter(|(_, (pull, _, _))| *pull == number)
        .map(|(id, (_, who, body))| json!({ "id": id, "body": body, "user": { "login": who } }))
        .skip(per_page * (page - 1))
        .take(per_page)
        .collect();
    Ok(Json(Value::Array(on)))
}

async fn add(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((_, _, number)): Path<(String, String, u64)>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    let who = allowed(&headers)?;
    let mut hub = hub.lock().unwrap();
    if !hub.pulls.contains_key(&number) {
        return Err(StatusCode::NOT_FOUND);
    }
    let id = hub.comments.keys().max().map_or(1, |last| last + 1);
    hub.comments.insert(id, (number, who.to_owned(), body["body"].as_str().unwrap_or_default().to_owned()));
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn edit(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((_, _, id)): Path<(String, String, u64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    let who = allowed(&headers)?;
    let mut hub = hub.lock().unwrap();
    let comment = hub.comments.get_mut(&id).ok_or(StatusCode::NOT_FOUND)?;
    if comment.1 != who {
        return Err(StatusCode::FORBIDDEN);
    }
    comment.2 = body["body"].as_str().unwrap_or_default().to_owned();
    Ok(Json(json!({ "id": id })))
}

/// The adapter, and the stand-in GitHub it talks to, which the contract sets up through `PullRequestHost`.
struct Hosted {
    github: GitHubPullRequests,
    hub: Shared,
}

impl PullRequests for Hosted {
    async fn open_for(&self, repo: &RepoRef, branch: &str) -> Result<Vec<u64>, PullRequestError> {
        self.github.open_for(repo, branch).await
    }

    async fn upsert_comment(
        &self,
        repo: &RepoRef,
        number: u64,
        comment: &KeptComment,
    ) -> Result<(), PullRequestError> {
        self.github.upsert_comment(repo, number, comment).await
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self { github: self.github.holding(token), hub: Arc::clone(&self.hub) }
    }
}

impl PullRequestHost for Hosted {
    fn open(&self, repo: &RepoRef, number: u64, branch: &str) {
        self.hub.lock().unwrap().pulls.insert(number, (repo.to_string(), branch.to_owned(), true));
    }

    fn close(&self, number: u64) {
        if let Some(pull) = self.hub.lock().unwrap().pulls.get_mut(&number) {
            pull.2 = false;
        }
    }

    fn comment_as(&self, number: u64, who: &str, text: &str) {
        let mut hub = self.hub.lock().unwrap();
        let id = hub.comments.keys().max().map_or(1, |last| last + 1);
        hub.comments.insert(id, (number, who.to_owned(), text.to_owned()));
    }

    fn comments(&self, number: u64) -> Vec<String> {
        let hub = self.hub.lock().unwrap();
        hub.comments
            .values()
            .filter(|(pull, _, _)| *pull == number)
            .map(|(_, _, body)| body.clone())
            .collect()
    }

    fn authors(&self, number: u64) -> Vec<String> {
        let hub = self.hub.lock().unwrap();
        hub.comments.values().filter(|(pull, _, _)| *pull == number).map(|(_, who, _)| who.clone()).collect()
    }

    fn someone_else(&self) -> (RepoToken, String) {
        (RepoToken::new(APP_TOKEN, weft_domain::Timestamp::from_millis(1)), APP_BOT.to_owned())
    }
}

async fn make() -> (Hosted, ()) {
    let hub = Shared::default();
    let app = Router::new()
        .route("/repos/{owner}/{name}/pulls", get(pulls))
        .route("/repos/{owner}/{name}/issues/{number}/comments", get(comments).post(add))
        .route("/repos/{owner}/{name}/issues/comments/{id}", patch(edit))
        .with_state(Arc::clone(&hub));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (Hosted { github: GitHubPullRequests::at(TOKEN, &base, &Trust::default()), hub }, ())
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::pull_requests_contract!(async make(), run);

#[test]
fn says_when_github_will_not_take_the_token() {
    run(async {
        let (hosted, ()) = make().await;
        let wrong = GitHubPullRequests::at("not-the-token", &hosted.github.api, &Trust::default());
        let shop = RepoRef::parse("acme/shop").unwrap();
        assert!(matches!(wrong.open_for(&shop, "main").await, Err(PullRequestError::Refused(_))));
        let unreachable = GitHubPullRequests::at(TOKEN, "http://127.0.0.1:1", &Trust::default());
        assert!(matches!(unreachable.open_for(&shop, "main").await, Err(PullRequestError::Unavailable(_))));
    });
}

#[test]
fn writes_nothing_without_a_token_and_everything_with_the_one_it_holds() {
    run(async {
        let (hosted, ()) = make().await;
        let shop = RepoRef::parse("acme/shop").unwrap();
        hosted.open(&shop, 1, "feature/x");
        let anyone = GitHubPullRequests::without_token(&hosted.github.api, &Trust::default());
        let hi = weft_testkit::pull_requests::saying("Ready");
        let refused = anyone.upsert_comment(&shop, 1, &hi).await;
        assert!(matches!(refused, Err(PullRequestError::Refused(_))), "{refused:?}");
        let token = RepoToken::new(APP_TOKEN, weft_domain::Timestamp::from_millis(1));
        anyone.holding(&token).upsert_comment(&shop, 1, &hi).await.unwrap();
        assert_eq!(hosted.authors(1), [APP_BOT]);
        assert!(!format!("{:?}", anyone.holding(&token)).contains(APP_TOKEN), "the token stays out of Debug");
    });
}

/// A long discussion before Weft's first comment put it on GitHub's second page, where Weft did not look: each deploy
/// then added one more to the pull request.
#[test]
fn finds_its_own_comment_past_githubs_first_page() {
    run(async {
        let (hosted, ()) = make().await;
        let shop = RepoRef::parse("acme/shop").unwrap();
        hosted.open(&shop, 1, "feature/x");
        for n in 0..130 {
            hosted.comment_as(1, "octocat", &format!("remark {n}"));
        }
        let [first, second] = ["first", "second"].map(weft_testkit::pull_requests::saying);
        for deploy in [&first, &second] {
            hosted.upsert_comment(&shop, 1, deploy).await.unwrap();
        }
        let ours: Vec<String> = hosted.comments(1).into_iter().filter(|body| second.is_in(body)).collect();
        assert_eq!(ours, [second.body()]);
    });
}

#[test]
fn never_follows_a_redirect_off_githubs_api() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let shop = RepoRef::parse("acme/shop").unwrap();
        assert!(
            GitHubPullRequests::at("the-token", &vendor.url, &Trust::default())
                .open_for(&shop, "feature")
                .await
                .is_err()
        );
        assert!(
            GitHubPullRequests::without_token(&vendor.url, &Trust::default())
                .open_for(&shop, "feature")
                .await
                .is_err()
        );
        vendor.assert_nothing_followed();
    });
}

#[test]
fn asks_on_no_connection_github_may_be_closing() {
    let github = Closing::after(1, "[]");
    let (pulls, shop) = (
        GitHubPullRequests::at("the-token", &github.url, &Trust::default()),
        RepoRef::parse("acme/shop").unwrap(),
    );
    pulls.open_for_blocking(&shop, "one").expect("the first branch's");
    pulls.open_for_blocking(&shop, "two").expect("the second's");
    assert_eq!(github.arrived().len(), 2, "each call arrived once: {:?}", github.arrived());
}

/// A comment that was lost may have been made: sent again by itself, it would stand there twice.
#[test]
fn a_comment_lost_on_the_way_is_not_sent_again() {
    let github = Closing::after(0, "[]");
    let path = "/repos/acme/shop/issues/1/comments";
    let lost =
        GitHubPullRequests::at("the-token", &github.url, &Trust::default()).send("POST", path, "a comment");
    assert!(matches!(lost, Err(PullRequestError::Unavailable(_))), "{lost:?}");
    assert_eq!(github.arrived(), [format!("POST {path}")]);
}
