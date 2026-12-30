//! The adapter against a stand-in for GitHub's comparison of two commits, answering as the real one did when it was
//! asked on 2026-12-30: the changed lines in every file's `patch`, and at most 300 files. No test reaches the real one.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::routing::get;
use serde_json::{Value, json};
use weft_testkit::repo_changes::{ChangesHost, Touched};

use super::*;

const TOKEN: &str = "ghs_reads-one-repository";
/// A line of a team's private code.
const CODE: &str = "let price = the_secret_formula();";

#[derive(Debug, Default)]
struct Hub {
    /// Each comparison by its repository and `base...head`.
    compared: BTreeMap<(String, String), Value>,
    askers: Vec<Option<String>>,
}

type Shared = Arc<Mutex<Hub>>;

async fn compare(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name, basehead)): Path<(String, String, String)>,
    RawQuery(query): RawQuery,
) -> (StatusCode, String) {
    let mut hub = hub.lock().unwrap();
    let bearer = headers.get("authorization").and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
    hub.askers.push(bearer.map(str::to_owned));
    assert_eq!(query.as_deref(), Some("per_page=1"), "{basehead}");
    match hub.compared.get(&(format!("{owner}/{name}"), basehead)) {
        Some(comparison) => (StatusCode::OK, comparison.to_string()),
        None => (StatusCode::NOT_FOUND, json!({ "message": "Not Found" }).to_string()),
    }
}

/// The adapter, and the stand-in GitHub it talks to, which the contract sets up through `ChangesHost`.
struct Hosted {
    github: GitHubRepoChanges,
    hub: Shared,
}

impl RepoChanges for Hosted {
    async fn between(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
    ) -> Result<Changes, RepoChangesError> {
        self.github.between(repo, base, head).await
    }

    fn holding(&self, token: &RepoToken) -> Self {
        Self { github: self.github.holding(token), hub: Arc::clone(&self.hub) }
    }
}

impl Hosted {
    fn answers(&self, repo: &RepoRef, base: &ChangesBase, head: &str, comparison: Value) {
        let base = match base {
            ChangesBase::Commit(id) => id.clone(),
            ChangesBase::Branch(name) => format!("heads/{name}"),
        };
        let asked = (repo.to_string(), format!("{base}...{head}"));
        self.hub.lock().unwrap().compared.insert(asked, comparison);
    }
}

fn file(status: &str, name: &str) -> Value {
    json!({ "filename": name, "status": status, "patch": format!("@@ -1 +1 @@\n+{CODE}") })
}

fn many(count: usize) -> Value {
    let files: Vec<Value> = (0..count).map(|n| file("modified", &format!("src/{n}.rs"))).collect();
    json!({ "status": "ahead", "files": files })
}

impl ChangesHost for Hosted {
    fn compared(
        &self,
        repo: &RepoRef,
        base: &ChangesBase,
        head: &str,
        base_in_history: bool,
        files: &[Touched],
    ) {
        let files: Vec<Value> = files
            .iter()
            .map(|touched| match *touched {
                Touched::Added(name) => file("added", name),
                Touched::Changed(name) => file("modified", name),
                Touched::Removed(name) => file("removed", name),
                Touched::Moved { from, to } => {
                    let mut moved = file("renamed", to);
                    moved["previous_filename"] = json!(from);
                    moved
                }
            })
            .collect();
        let status = if base_in_history { "ahead" } else { "diverged" };
        self.answers(repo, base, head, json!({ "status": status, "files": files }));
    }

    fn compared_past_the_most(&self, repo: &RepoRef, base: &ChangesBase, head: &str) {
        self.answers(repo, base, head, many(MOST_FILES));
    }

    fn askers(&self) -> Vec<Option<String>> {
        self.hub.lock().unwrap().askers.clone()
    }
}

async fn served(app: Router) -> GitHubRepoChanges {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    GitHubRepoChanges::without_token(&base, &Trust::default())
}

async fn make() -> (Hosted, ()) {
    let hub = Shared::default();
    let app = Router::new()
        .route("/repos/{owner}/{name}/compare/{basehead}", get(compare))
        .with_state(Arc::clone(&hub));
    (Hosted { github: served(app).await, hub }, ())
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::repo_changes_contract!(async make(), run);

/// What `github` says changed in acme/shop between two commits, asked with the token.
async fn asked(github: &GitHubRepoChanges) -> Result<Changes, RepoChangesError> {
    let token = RepoToken::new(TOKEN, weft_domain::Timestamp::from_millis(1));
    let base = ChangesBase::Commit("a".repeat(40));
    github.holding(&token).between(&RepoRef::parse("acme/shop").unwrap(), &base, &"b".repeat(40)).await
}

/// What a GitHub that answers everything with `status` and `body` comes to.
async fn told(status: u16, body: String) -> Result<Changes, RepoChangesError> {
    let status = StatusCode::from_u16(status).unwrap();
    asked(&served(Router::new().fallback(move || async move { (status, body) })).await).await
}

fn names(changes: Changes) -> Vec<String> {
    match changes.files {
        ChangedFiles::All(names) => names,
        ChangedFiles::TooManyToSay => panic!("too many to say"),
    }
}

#[test]
fn a_list_one_short_of_githubs_most_is_whole() {
    run(async {
        assert_eq!(names(told(200, many(299).to_string()).await.unwrap()).len(), 299);
        for count in [300, 301] {
            let files = told(200, many(count).to_string()).await.unwrap().files;
            assert_eq!(files, ChangedFiles::TooManyToSay, "{count}");
        }
    });
}

#[test]
fn a_copy_leaves_the_file_it_was_made_of_unchanged() {
    run(async {
        let mut copy = file("copied", "b.rs");
        copy["previous_filename"] = json!("a.rs");
        let changes = told(200, json!({ "status": "ahead", "files": [copy] }).to_string()).await;
        assert_eq!(names(changes.unwrap()), ["b.rs"]);
    });
}

#[test]
fn githubs_status_says_whether_the_base_is_in_the_heads_history() {
    run(async {
        for (status, is) in [("ahead", true), ("identical", true), ("behind", false), ("diverged", false)] {
            let body = json!({ "status": status, "files": [file("modified", "a.rs")] }).to_string();
            let changes = told(200, body).await.unwrap();
            assert_eq!((changes.base_in_history, names(changes)), (is, vec!["a.rs".to_owned()]), "{status}");
        }
    });
}

#[test]
fn a_branch_stays_one_part_of_the_path() {
    run(async {
        let github = served(Router::new().fallback(|uri: Uri| async move {
            let asked = json!([{ "filename": uri.to_string(), "status": "added" }]);
            json!({ "status": "ahead", "files": asked }).to_string()
        }))
        .await;
        let (shop, head) = (RepoRef::parse("acme/shop").unwrap(), "b".repeat(40));
        let base = ChangesBase::Branch("a/b#c?d%e&f".to_owned());
        let changes = github.between(&shop, &base, &head).await.unwrap();
        let path = "/repos/acme/shop/compare/heads%2Fa%2Fb%23c%3Fd%25e%26f...";
        assert_eq!(names(changes), [format!("{path}{head}?per_page=1")]);
    });
}

/// Each way GitHub gives no whole answer is an error that says why, and holds neither the code it sent nor the token.
#[test]
fn what_github_does_not_tell_is_an_error_with_its_reason_and_none_of_the_code() {
    let cases: [(u16, String, bool, &str); 13] = [
        (401, CODE.to_owned(), true, "401"),
        (403, CODE.to_owned(), true, "403"),
        (404, CODE.to_owned(), true, "404"),
        (429, CODE.to_owned(), false, "429"),
        (500, CODE.to_owned(), false, "500"),
        (503, CODE.to_owned(), false, "503"),
        (200, json!({ "status": "ahead", "message": CODE }).to_string(), false, "names no files"),
        (200, json!({ "status": CODE, "files": [] }).to_string(), false, "a status Weft does not know"),
        (200, json!({ "files": [file("added", "a.rs")] }).to_string(), false, "has no status"),
        (200, json!({ "status": "ahead", "files": CODE }).to_string(), false, "not a comparison"),
        (200, json!({ "status": "ahead", "files": [CODE] }).to_string(), false, "not a comparison"),
        (200, format!("{{\"status\":\"ahead\",\"files\":[{{\"patch\":\"{CODE}"), false, "not whole JSON"),
        (
            200,
            json!({ "status": "ahead", "files": [file("renamed", CODE)] }).to_string(),
            false,
            "from nowhere",
        ),
    ];
    run(async {
        for (status, body, refused, why) in cases {
            let error = told(status, body).await.expect_err(why);
            assert_eq!(matches!(error, RepoChangesError::Refused(_)), refused, "{error:?}");
            assert!(error.to_string().contains(why), "{error} says not: {why}");
            for kept in [CODE, "secret_formula", TOKEN] {
                assert!(!format!("{error} {error:?}").contains(kept), "{error:?}");
            }
        }
    });
}

#[test]
fn the_token_stays_out_of_debug() {
    let token = RepoToken::new(TOKEN, weft_domain::Timestamp::from_millis(1));
    let github = GitHubRepoChanges::without_token("https://api.github.com", &Trust::default());
    assert!(!format!("{:?}", github.holding(&token)).contains(TOKEN));
}

#[test]
fn gives_up_on_a_github_that_does_not_answer() {
    // It takes the connection, and says nothing on it.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let github = GitHubRepoChanges {
        http: crate::calling_within(&Trust::default(), Duration::from_millis(200)),
        ..GitHubRepoChanges::without_token(
            &format!("http://{}", silent.local_addr().unwrap()),
            &Trust::default(),
        )
    };
    let error = run(asked(&github)).unwrap_err();
    assert!(matches!(&error, RepoChangesError::Unavailable(why) if why.contains("timeout")), "{error:?}");
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    let vendor = weft_testkit::endless::Endless::start();
    let error = run(asked(&GitHubRepoChanges::without_token(&vendor.url, &Trust::default()))).unwrap_err();
    assert!(error.to_string().contains(&format!("more than the {MOST_ANSWER} bytes")), "{error}");
    vendor.assert_cut_off_at(MOST_ANSWER);
}

#[test]
fn never_follows_a_redirect_off_githubs_api() {
    let vendor = weft_testkit::redirect::Redirecting::start();
    let error = run(asked(&GitHubRepoChanges::without_token(&vendor.url, &Trust::default()))).unwrap_err();
    assert!(error.to_string().contains("302"), "{error}");
    vendor.assert_nothing_followed();
}
