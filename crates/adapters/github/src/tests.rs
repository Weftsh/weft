//! The adapter against a stand-in for GitHub, answering as GitHub's documentation says it does: no test
//! reaches the real GitHub.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use super::*;

const SECRET: &str = "the-client-secret";
const TOKEN: &str = "gho_issued-for-octocat";
const CODE: &str = "code-for-octocat";
/// One it issued when asked with the contract's challenge.
const CONFIRMING: &str = "code-for-octocat-confirming";

/// Codes GitHub issued and has not seen used.
type Codes = Arc<Mutex<BTreeSet<String>>>;

/// One field of an `application/x-www-form-urlencoded` body.
fn form_field(body: &str, name: &str) -> String {
    let raw = body.split('&').find_map(|pair| pair.strip_prefix(&format!("{name}="))).unwrap_or_default();
    let bytes = raw.replace('+', " ").into_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap(), 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

async fn access_token(State(codes): State<Codes>, body: String) -> Json<Value> {
    let field = |name: &str| form_field(&body, name);
    if field("client_secret") != SECRET {
        return Json(json!({ "error": "incorrect_client_credentials" }));
    }
    if field("redirect_uri") != weft_testkit::github_sign_in::REDIRECT {
        return Json(json!({ "error": "redirect_uri_mismatch" }));
    }
    let unproven =
        field("code") == CONFIRMING && field("code_verifier") != weft_testkit::github_sign_in::VERIFIER;
    if codes.lock().unwrap().remove(&field("code")) && !unproven {
        Json(json!({ "access_token": TOKEN, "token_type": "bearer", "scope": "read:org" }))
    } else {
        Json(
            json!({ "error": "bad_verification_code", "error_description": "The code passed is incorrect or expired." }),
        )
    }
}

fn signed_in(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {TOKEN}"))
        && headers.get("user-agent").is_some()
}

async fn user(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    signed_in(&headers)
        .then(|| Json(json!({ "id": 583_231, "login": "Octocat", "name": "The Octocat", "created_at": "2011-01-25T18:44:36Z" })))
        .ok_or(StatusCode::UNAUTHORIZED)
}

async fn orgs(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    signed_in(&headers).then(|| Json(json!([{ "login": "Acme", "id": 1 }]))).ok_or(StatusCode::UNAUTHORIZED)
}

async fn teams(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    signed_in(&headers)
        .then(|| Json(json!([{ "slug": "design", "name": "Design", "organization": { "login": "Acme" } }])))
        .ok_or(StatusCode::UNAUTHORIZED)
}

/// The page asked for of a list of 130, each made by `one`, as GitHub cuts it: 100 at most, 30 where none is asked for.
fn page_of_130(query: &BTreeMap<String, String>, one: impl Fn(usize) -> Value) -> Json<Value> {
    let asked = |name: &str, or: usize| query.get(name).and_then(|n| n.parse().ok()).unwrap_or(or);
    let per_page = asked("per_page", 30).min(100);
    Json((0..130).skip(per_page * (asked("page", 1) - 1)).take(per_page).map(one).collect())
}

/// Every organisation they are in, with their role: GitHub lists pending invitations too unless asked not to.
async fn memberships(headers: HeaderMap, query: axum::extract::RawQuery) -> Result<Json<Value>, StatusCode> {
    if !signed_in(&headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let invited = json!({ "role": "admin", "state": "pending", "organization": { "login": "Initech" } });
    let active = json!({ "role": "admin", "state": "active", "organization": { "login": "Acme" } });
    let active_only = query.0.is_some_and(|q| q.contains("state=active"));
    Ok(Json(if active_only { json!([active]) } else { json!([active, invited]) }))
}

/// A stand-in GitHub on a port of its own, and the adapter pointed at it.
async fn make() -> ((GitHubOAuth, String, String), ()) {
    let codes: Codes = Arc::new(Mutex::new(BTreeSet::from([CODE.to_owned(), CONFIRMING.to_owned()])));
    let app = Router::new()
        .route("/login/oauth/access_token", post(access_token))
        .route("/user", get(user))
        .route("/user/orgs", get(orgs))
        .route("/user/teams", get(teams))
        .route("/user/memberships/orgs", get(memberships))
        .with_state(codes);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (
        (
            GitHubOAuth::at("Iv1.client", SECRET, &base, &base, &Trust::default()),
            CODE.to_owned(),
            CONFIRMING.to_owned(),
        ),
        (),
    )
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::github_sign_in_contract!(async make(), run);

/// A preview that lets in the last of 130 organisations, or a team of it, turned away a person who is in it.
#[test]
fn reads_every_organisation_and_team_of_someone_in_more_than_a_page_of_them() {
    use axum::extract::Query;
    type Asked = Query<BTreeMap<String, String>>;
    let org = |n: usize| json!({ "login": format!("Org-{n}") });
    let app = Router::new()
        .route("/login/oauth/access_token", post(access_token))
        .with_state(Codes::new(Mutex::new(BTreeSet::from(["a-code".to_owned()]))))
        .route("/user", get(user))
        .route("/user/orgs", get(move |Query(q): Asked| async move { page_of_130(&q, org) }))
        .route(
            "/user/teams",
            get(move |Query(q): Asked| async move {
                page_of_130(&q, |n| json!({ "slug": "design", "organization": org(n) }))
            }),
        )
        .route(
            "/user/memberships/orgs",
            get(move |Query(q): Asked| async move {
                page_of_130(&q, |n| json!({ "role": "admin", "organization": org(n) }))
            }),
        );
    run(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let github = GitHubOAuth::at("Iv1.client", SECRET, &base, &base, &Trust::default());
        let person = github.identify("a-code", weft_testkit::github_sign_in::REDIRECT, None).await.unwrap();
        assert_eq!((person.orgs.len(), person.teams.len(), person.admin_of.len()), (130, 130, 130));
        assert!(person.orgs.contains("org-129") && person.teams.contains("org-129/design"));
    });
}

#[test]
fn says_github_is_unreachable_rather_than_that_the_person_was_refused() {
    let github = GitHubOAuth::at("id", SECRET, "http://127.0.0.1:1", "http://127.0.0.1:1", &Trust::default());
    let answer = run(github.identify("code", weft_testkit::github_sign_in::REDIRECT, None));
    assert!(matches!(answer, Err(GitHubError::Unavailable(_))), "{answer:?}");
}

#[test]
fn refuses_when_the_apps_secret_is_wrong() {
    run(async {
        let ((good, code, _), ()) = make().await;
        let wrong = GitHubOAuth::at("id", "not-the-secret", &good.web, &good.api, &Trust::default());
        let answer = wrong.identify(&code, weft_testkit::github_sign_in::REDIRECT, None).await;
        assert_eq!(answer, Err(GitHubError::Refused("incorrect_client_credentials".to_owned())));
    });
}

#[test]
fn never_follows_a_redirect_off_github_and_so_never_hands_the_apps_secret_there() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let github =
            GitHubOAuth::at("the-client", "the-apps-secret", &vendor.url, &vendor.url, &Trust::default());
        assert!(github.identify("a-code", "https://weft.test/back", None).await.is_err());
        vendor.assert_nothing_followed();
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        let github =
            GitHubOAuth::at("the-client", "the-apps-secret", &vendor.url, &vendor.url, &Trust::default());
        assert!(github.identify("a-code", "https://weft.test/back", None).await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
