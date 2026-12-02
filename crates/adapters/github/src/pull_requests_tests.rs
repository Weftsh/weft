//! The adapter against a stand-in for GitHub's pull request and comment endpoints, answering as GitHub's
//! documentation says: only the token's own comments can be edited. No test reaches the real GitHub.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, patch};
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_testkit::pull_requests::PullRequestHost;

use super::*;

const TOKEN: &str = "github_pat_for-weft";
/// Who the token is, as GitHub would say.
const BOT: &str = "weft-bot";

#[derive(Debug, Default)]
struct Hub {
    /// Pull requests by number: (repository, head branch, open).
    pulls: BTreeMap<u64, (String, String, bool)>,
    /// Comments by id: (pull request, author, body).
    comments: BTreeMap<u64, (u64, String, String)>,
}

type Shared = Arc<Mutex<Hub>>;

fn allowed(headers: &HeaderMap) -> Result<(), StatusCode> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok());
    if bearer == Some(&format!("Bearer {TOKEN}")) && headers.get("user-agent").is_some() {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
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
) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    let hub = hub.lock().unwrap();
    let on: Vec<Value> = hub
        .comments
        .iter()
        .filter(|(_, (pull, _, _))| *pull == number)
        .map(|(id, (_, who, body))| json!({ "id": id, "body": body, "user": { "login": who } }))
        .collect();
    Ok(Json(Value::Array(on)))
}

async fn add(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((_, _, number)): Path<(String, String, u64)>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    allowed(&headers)?;
    let mut hub = hub.lock().unwrap();
    if !hub.pulls.contains_key(&number) {
        return Err(StatusCode::NOT_FOUND);
    }
    let id = hub.comments.keys().max().map_or(1, |last| last + 1);
    hub.comments.insert(id, (number, BOT.to_owned(), body["body"].as_str().unwrap_or_default().to_owned()));
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn edit(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((_, _, id)): Path<(String, String, u64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    let mut hub = hub.lock().unwrap();
    let comment = hub.comments.get_mut(&id).ok_or(StatusCode::NOT_FOUND)?;
    if comment.1 != BOT {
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
        marker: &str,
        body: &str,
    ) -> Result<(), PullRequestError> {
        self.github.upsert_comment(repo, number, marker, body).await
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
    (Hosted { github: GitHubPullRequests::at(TOKEN, &base), hub }, ())
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::pull_requests_contract!(async make(), run);

#[test]
fn says_when_github_will_not_take_the_token() {
    run(async {
        let (hosted, ()) = make().await;
        let wrong = GitHubPullRequests::at("not-the-token", &hosted.github.api);
        let shop = RepoRef::parse("acme/shop").unwrap();
        assert!(matches!(wrong.open_for(&shop, "main").await, Err(PullRequestError::Refused(_))));
        let unreachable = GitHubPullRequests::at(TOKEN, "http://127.0.0.1:1");
        assert!(matches!(unreachable.open_for(&shop, "main").await, Err(PullRequestError::Unavailable(_))));
    });
}
