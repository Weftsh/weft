//! The App's adapter against a stand-in for GitHub's App endpoints, answering as GitHub's documentation says:
//! every call as the App carries a JWT the stand-in checks against the App's public key, and a token asked for
//! by repository name is for the repository of that name in the installation's own account. Keys are made by
//! `openssl` as the test runs, so no private key is ever committed. No test reaches the real GitHub.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use ring::signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use serde_json::{Value, json};
use weft_testkit::closing::Closing;
use weft_testkit::github_app::AppHost;

use super::*;

const APP_ID: &str = "1234";

/// A fresh RSA key as `openssl` writes it: PKCS#1 (as GitHub hands out) or PKCS#8.
fn openssl_key(pkcs1: bool) -> String {
    let args: &[&str] = if pkcs1 {
        &["genrsa", "-traditional", "2048"]
    } else {
        &["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"]
    };
    let out =
        std::process::Command::new("openssl").args(args).output().expect("openssl makes the test's keys");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

pub(crate) fn the_apps_key() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| openssl_key(true))
}

fn app_at(url: &str, key: &str) -> GitHubAppClient {
    GitHubAppClient::at(APP_ID, "weft-test", key, url, url, &Trust::default()).unwrap()
}

/// An installation as GitHub holds it: its account, the account's kind, and repositories as (full name, private).
type Installed = (String, AccountKind, Vec<(String, bool)>);

#[derive(Debug, Default)]
struct Hub {
    /// The App's public key, as GitHub keeps it.
    public: Vec<u8>,
    /// Installations by id.
    installations: BTreeMap<u64, Installed>,
    /// Tokens issued: installation, the repositories they may read (all, when empty), what they were asked for.
    tokens: BTreeMap<String, (u64, Vec<String>, Value)>,
    revoked: Vec<String>,
    /// Each repository's default branch, by full name, where a test named one other than `main`.
    default_branches: BTreeMap<String, String>,
    /// The events the App is subscribed to, as its answer has them; null leaves them out of it.
    events: Value,
    /// The `authorization` of every call that asked for the App itself.
    asked_as: Vec<String>,
}

type Shared = Arc<Mutex<Hub>>;

/// The App, as a call's JWT proves it: signed with its key, issued by it, lasting at most ten minutes.
fn as_the_app(hub: &Hub, headers: &HeaderMap) -> Result<(), StatusCode> {
    let jwt =
        headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    let parts: Vec<&str> = jwt.ok_or(StatusCode::UNAUTHORIZED)?.split('.').collect();
    let [header, claims, signature] = parts[..] else { return Err(StatusCode::UNAUTHORIZED) };
    let signature = URL_SAFE_NO_PAD.decode(signature).map_err(|_| StatusCode::UNAUTHORIZED)?;
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &hub.public)
        .verify(format!("{header}.{claims}").as_bytes(), &signature)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(header).unwrap()).unwrap();
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let (iat, exp) = (claims["iat"].as_u64().unwrap(), claims["exp"].as_u64().unwrap());
    let fine =
        header["alg"] == "RS256" && claims["iss"] == APP_ID && iat <= now && now < exp && exp - iat <= 600;
    fine.then_some(()).ok_or(StatusCode::UNAUTHORIZED)
}

/// The App itself, with much else GitHub says of it.
async fn the_app(State(hub): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    let mut hub = hub.lock().unwrap();
    hub.asked_as.push(headers["authorization"].to_str().unwrap().to_owned());
    as_the_app(&hub, &headers)?;
    let mut answer = json!({ "id": 1234, "slug": "weft-test", "permissions": { "contents": "read" } });
    if !hub.events.is_null() {
        answer["events"] = hub.events.clone();
    }
    Ok(Json(answer))
}

async fn installation(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Result<Json<Value>, StatusCode> {
    let hub = hub.lock().unwrap();
    as_the_app(&hub, &headers)?;
    let (account, kind, _) = hub.installations.get(&id).ok_or(StatusCode::NOT_FOUND)?;
    let kind = if *kind == AccountKind::Organization { "Organization" } else { "User" };
    Ok(Json(json!({ "id": id, "account": { "login": account, "type": kind } })))
}

/// Repositories are named without their owner: GitHub finds each among the installation's own.
async fn access_token(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let mut hub = hub.lock().unwrap();
    as_the_app(&hub, &headers)
        .map_err(|s| (s, Json(json!({ "message": "A JSON web token could not be decoded" }))))?;
    let (account, _, covered) =
        hub.installations.get(&id).ok_or((StatusCode::NOT_FOUND, Json(json!({ "message": "Not Found" }))))?;
    let asked: Vec<&str> = body["repositories"]
        .as_array()
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut repos = Vec::new();
    for name in &asked {
        let full = format!("{account}/{name}");
        let Some((found, private)) = covered.iter().find(|(r, _)| r.eq_ignore_ascii_case(&full)) else {
            let message = "There is at least one repository that does not exist or is not accessible to the parent installation.";
            return Err((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "message": message }))));
        };
        repos.push(json!({ "full_name": found, "private": private }));
    }
    let token = format!("ghs_{}_{}", id, hub.tokens.len());
    let names = repos.iter().map(|r| r["full_name"].as_str().unwrap().to_owned()).collect();
    hub.tokens.insert(token.clone(), (id, names, body.clone()));
    let mut answer =
        json!({ "token": token, "expires_at": "2026-12-03T11:00:00Z", "permissions": body["permissions"] });
    if !asked.is_empty() {
        answer["repositories"] = Value::Array(repos);
    }
    Ok((StatusCode::CREATED, Json(answer)))
}

fn installation_token(hub: &Hub, headers: &HeaderMap) -> Result<String, StatusCode> {
    let token =
        headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    let token = token.filter(|t| hub.tokens.contains_key(*t) && !hub.revoked.iter().any(|r| r == t));
    token.map(str::to_owned).ok_or(StatusCode::UNAUTHORIZED)
}

async fn repositories(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, usize>>,
) -> Result<Json<Value>, StatusCode> {
    let hub = hub.lock().unwrap();
    let (id, only, _) = &hub.tokens[&installation_token(&hub, &headers)?];
    let (per_page, page) =
        (query.get("per_page").copied().unwrap_or(30), query.get("page").copied().unwrap_or(1));
    let all: Vec<Value> = hub.installations[id]
        .2
        .iter()
        .filter(|(name, _)| only.is_empty() || only.contains(name))
        .map(|(name, private)| {
            let branch = hub.default_branches.get(name).map_or("main", String::as_str);
            json!({ "full_name": name, "private": private, "default_branch": branch })
        })
        .collect();
    let shown: Vec<Value> = all.iter().skip(per_page * (page - 1)).take(per_page).cloned().collect();
    Ok(Json(json!({ "total_count": all.len(), "repositories": shown })))
}

async fn revoke(State(hub): State<Shared>, headers: HeaderMap) -> Result<StatusCode, StatusCode> {
    let mut hub = hub.lock().unwrap();
    let token = installation_token(&hub, &headers)?;
    hub.revoked.push(token);
    Ok(StatusCode::NO_CONTENT)
}

/// The adapter, and the stand-in it talks to, which a test sets up as GitHub would be.
struct Hosted {
    client: GitHubAppClient,
    hub: Shared,
}

impl GitHubApp for Hosted {
    fn install_url(&self) -> String {
        self.client.install_url()
    }
    fn account(
        &self,
        id: u64,
    ) -> impl std::future::Future<Output = Result<InstallationAccount, GitHubError>> + Send {
        self.client.account(id)
    }
    fn repositories(
        &self,
        id: u64,
    ) -> impl std::future::Future<Output = Result<Vec<InstalledRepo>, GitHubError>> + Send {
        self.client.repositories(id)
    }
    fn repo_token(
        &self,
        id: u64,
        repo: &RepoRef,
    ) -> impl std::future::Future<Output = Result<RepoToken, GitHubError>> + Send {
        self.client.repo_token(id, repo)
    }
    fn comment_token(
        &self,
        id: u64,
        repo: &RepoRef,
    ) -> impl std::future::Future<Output = Result<RepoToken, GitHubError>> + Send {
        self.client.comment_token(id, repo)
    }
    fn events(
        &self,
    ) -> impl std::future::Future<Output = Result<std::collections::BTreeSet<String>, GitHubError>> + Send
    {
        self.client.events()
    }
}

impl AppHost for Hosted {
    fn install(&self, id: u64, account: &str, kind: AccountKind, repos: &[(&str, bool)]) {
        let repos = repos.iter().map(|(name, private)| ((*name).to_owned(), *private)).collect();
        self.hub.lock().unwrap().installations.insert(id, (account.to_owned(), kind, repos));
    }
    fn name_default_branch(&self, repo: &str, branch: &str) {
        self.hub.lock().unwrap().default_branches.insert(repo.to_owned(), branch.to_owned());
    }
    fn subscribe(&self, events: &[&str]) {
        self.hub.lock().unwrap().events = json!(events);
    }
}

async fn make_with(key: &str) -> (Hosted, ()) {
    let public = key_of(the_apps_key()).unwrap().public_key().as_ref().to_vec();
    let hub: Shared = Arc::new(Mutex::new(Hub { public, ..Hub::default() }));
    let app = Router::new()
        .route("/app", get(the_app))
        .route("/app/installations/{id}", get(installation))
        .route("/app/installations/{id}/access_tokens", post(access_token))
        .route("/installation/repositories", get(repositories))
        .route("/installation/token", delete(revoke))
        .with_state(hub.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (Hosted { client: app_at(&base, key), hub }, ())
}

async fn make() -> (Hosted, ()) {
    make_with(the_apps_key()).await
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::github_app_contract!(async make(), run);

fn repo(name: &str) -> RepoRef {
    RepoRef::parse(name).unwrap()
}

#[test]
fn asks_for_a_token_that_only_reads_the_contents_of_one_repository() {
    run(async {
        let (app, ()) = make().await;
        app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false), ("acme/secret", true)]);
        let token = app.repo_token(7, &repo("acme/secret")).await.unwrap();
        let hub = app.hub.lock().unwrap();
        let (_, repos, asked) = &hub.tokens[token.reveal()];
        assert_eq!(repos, &["acme/secret"]);
        assert_eq!(asked, &json!({ "repositories": ["secret"], "permissions": { "contents": "read" } }));
        assert_eq!(
            token.expires_at,
            Timestamp::from_millis(1_796_295_600_000),
            "11:00 UTC on 3 December 2026"
        );
    });
}

#[test]
fn asks_for_a_token_that_only_writes_the_pull_requests_of_one_repository() {
    run(async {
        let (app, ()) = make().await;
        app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false), ("acme/secret", true)]);
        let token = app.comment_token(7, &repo("acme/shop")).await.unwrap();
        let hub = app.hub.lock().unwrap();
        let (_, repos, asked) = &hub.tokens[token.reveal()];
        assert_eq!(repos, &["acme/shop"]);
        assert_eq!(asked, &json!({ "repositories": ["shop"], "permissions": { "pull_requests": "write" } }));
    });
}

#[test]
fn refuses_and_revokes_a_comment_token_for_the_same_name_in_the_installations_own_account() {
    run(async {
        let (app, ()) = make().await;
        app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false)]);
        let answer = app.comment_token(7, &repo("globex/shop")).await;
        assert!(matches!(answer, Err(GitHubError::Refused(_))), "{answer:?}");
        assert_eq!(app.hub.lock().unwrap().revoked.len(), 1, "the token GitHub gave went straight back");
    });
}

#[test]
fn refuses_and_revokes_a_token_for_the_same_name_in_the_installations_own_account() {
    run(async {
        let (app, ()) = make().await;
        // GitHub would give a token for acme/secret if asked for `secret` from acme's installation.
        app.install(7, "acme", AccountKind::Organization, &[("acme/secret", true)]);
        let answer = app.repo_token(7, &repo("globex/secret")).await;
        assert!(matches!(answer, Err(GitHubError::Refused(_))), "{answer:?}");
        let hub = app.hub.lock().unwrap();
        assert_eq!(hub.tokens.len(), 1, "GitHub issued one");
        assert_eq!(hub.revoked.len(), 1, "and Weft gave it straight back");
    });
}

#[test]
fn lists_every_page_of_repositories_and_gives_the_listing_token_back() {
    run(async {
        let (app, ()) = make().await;
        let names: Vec<String> = (0..230).map(|n| format!("acme/app-{n:03}")).collect();
        let repos: Vec<(&str, bool)> = names.iter().map(|n| (n.as_str(), false)).collect();
        app.install(7, "acme", AccountKind::Organization, &repos);
        assert_eq!(app.repositories(7).await.unwrap().len(), 230);
        let hub = app.hub.lock().unwrap();
        assert_eq!(hub.revoked.len(), hub.tokens.len(), "no listing token is left alive");
        assert_eq!(hub.tokens.values().next().unwrap().2["permissions"], json!({ "metadata": "read" }));
    });
}

#[test]
fn reads_a_pkcs8_key_as_well_as_the_pkcs1_key_github_hands_out() {
    assert!(GitHubAppClient::new(APP_ID, "weft", &openssl_key(false), &Trust::default()).is_ok());
    assert!(GitHubAppClient::new(APP_ID, "weft", the_apps_key(), &Trust::default()).is_ok());
    assert!(GitHubAppClient::new(APP_ID, "weft", "not a key", &Trust::default()).is_err());
}

#[test]
fn says_the_apps_own_key_is_wrong_rather_than_that_an_installation_refused() {
    run(async {
        let (app, ()) = make_with(&openssl_key(true)).await;
        app.install(7, "acme", AccountKind::Organization, &[]);
        let answer = app.account(7).await;
        assert!(
            matches!(&answer, Err(GitHubError::Unavailable(m)) if m.contains("WEFT_GITHUB_APP_KEY")),
            "{answer:?}"
        );
    });
}

#[test]
fn sends_people_to_install_the_app_by_its_name_and_keeps_its_key_out_of_debug() {
    let app = GitHubAppClient::new(APP_ID, "weft deploy", the_apps_key(), &Trust::default()).unwrap();
    assert_eq!(app.install_url(), "https://github.com/apps/weft%20deploy/installations/new");
    assert!(!format!("{app:?}").contains("PRIVATE"), "{app:?}");
}

#[test]
fn never_follows_a_redirect_off_githubs_api() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let app = app_at(&vendor.url, the_apps_key());
        assert!(app.account(7).await.is_err());
        vendor.assert_nothing_followed();
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        let app = app_at(&vendor.url, the_apps_key());
        assert!(app.account(7).await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}

#[test]
fn asks_on_no_connection_github_may_be_closing() {
    let github = Closing::after(1, r#"{"account":{"login":"acme","type":"Organization"}}"#);
    let app = app_at(&github.url, the_apps_key());
    app.account_blocking(7).expect("the first installation");
    app.account_blocking(8).expect("the second");
    assert_eq!(github.arrived(), ["GET /app/installations/7", "GET /app/installations/8"]);
}

#[path = "app_events_tests.rs"]
mod events;
