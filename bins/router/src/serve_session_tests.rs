//! Preview sessions from GitHub sign-in (decision 0014), tried the way an attacker would.

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::{Ed25519Signer, RandomTokens};
use weft_adapter_fakes::ManualClock;
use weft_contracts::{NamedGroups, PreviewGrant};
use weft_ports::{Signer, Tokens};
use weft_testkit::TempDir;

use crate::{RouterState, router};

const HOST: &str = "x--shop.preview.test";
const NOW: u64 = 1_000_000;

/// A preview of `prj_shop` that sign-in protects, with `members` on the team.
fn data(signer: &Ed25519Signer, members: &[&str]) -> TempDir {
    let dir = TempDir::new("router-session");
    let routes = json!({
        "routes": [
            {"host": HOST, "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
            {"host": "y--shop.preview.test", "project": "prj_shop", "revision": "rev_1", "environment": "preview"}
        ],
        "sign_in": {"url": "http://cp.test", "key": signer.public_key(), "members": members}
    });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let build = dir.path().join("builds/prj_shop/rev_1/dist");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("index.html"), "<h1>Preview</h1>").unwrap();
    let spec = json!({
        "source": "Vercel", "build": {"output_directory": "dist", "env": {}}, "services": [],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_shop/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

/// A session cookie for `host`, made the way the release before made one, with its verifier.
fn session(signer: &impl Signer, host: &str, login: &str, expires_at: u64, verifier: &str) -> String {
    session_as(signer, host, (login, None), expires_at, verifier)
}

/// A session cookie for the GitHub account a login was when it signed in, by its number.
fn session_as(
    signer: &impl Signer,
    host: &str,
    (login, github_id): (&str, Option<u64>),
    expires_at: u64,
    verifier: &str,
) -> String {
    let grant = PreviewGrant {
        host: host.to_owned(),
        project: "prj_shop".to_owned(),
        login: login.to_owned(),
        github_id,
        groups: NamedGroups::default(),
        issued_at: NOW,
        expires_at,
        challenge: RandomTokens.digest(verifier),
    };
    format!("weft_preview={}~{verifier}", grant.encode(|json| signer.sign(json)))
}

async fn open(dir: &TempDir, path: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
    open_at(dir, HOST, path, headers).await
}

/// `open`, with the Host header the browser sent.
async fn open_at(
    dir: &TempDir,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().uri(path).header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW + 1));
    let response = router(std::sync::Arc::new(state))
        .oneshot(request.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn opens_for_a_member_with_a_session_bound_to_this_browser() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let cookie = session(&signer, HOST, "octocat", NOW + 60_000, "wbt_verifier");
    let (status, _, body) = open(&dir, "/", &[("cookie", &cookie)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>Preview</h1>"));
}

/// The team knows who `octocat` is, by GitHub's number for the account: whoever has the login next is not them, and
/// they are still themselves under another.
#[tokio::test]
async fn opens_for_a_member_by_their_account_and_not_for_another_that_took_their_login() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let table = std::fs::read_to_string(dir.path().join("routes.json")).unwrap();
    let mut table: serde_json::Value = serde_json::from_str(&table).unwrap();
    table["sign_in"]["member_ids"] = json!({"octocat": 7});
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    let opened = async |login: &str, id: Option<u64>| {
        let cookie = session_as(&signer, HOST, (login, id), NOW + 60_000, "wbt_v");
        open(&dir, "/", &[("cookie", &cookie)]).await.0
    };
    assert_eq!(opened("octocat", Some(7)).await, StatusCode::OK);
    assert_eq!(opened("octocat", Some(9)).await, StatusCode::FORBIDDEN, "the login is somebody else's now");
    assert_eq!(opened("octocat-dev", Some(7)).await, StatusCode::OK, "the member, renamed");
    assert_eq!(opened("octocat", None).await, StatusCode::OK, "a grant from the release before");
}

#[tokio::test]
async fn refuses_a_grant_with_another_browsers_verifier() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let cookie = session(&signer, HOST, "octocat", NOW + 60_000, "wbt_verifier");
    let stolen = cookie.replace("~wbt_verifier", "~wbt_someone-elses");
    assert_eq!(open(&dir, "/", &[("cookie", &stolen)]).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn refuses_a_grant_another_key_signed() {
    let dir = data(&Ed25519Signer::ephemeral(), &["octocat"]);
    let forged = session(&Ed25519Signer::ephemeral(), HOST, "octocat", NOW + 60_000, "wbt_v");
    assert_eq!(open(&dir, "/", &[("cookie", &forged)]).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn refuses_a_grant_for_another_host_or_one_that_ran_out() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let elsewhere = session(&signer, "y--shop.preview.test", "octocat", NOW + 60_000, "wbt_v");
    assert_eq!(open(&dir, "/", &[("cookie", &elsewhere)]).await.0, StatusCode::UNAUTHORIZED);
    let expired = session(&signer, HOST, "octocat", NOW, "wbt_v");
    assert_eq!(open(&dir, "/", &[("cookie", &expired)]).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn refuses_someone_no_longer_on_the_team() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["hubot"]);
    let cookie = session(&signer, HOST, "octocat", NOW + 60_000, "wbt_v");
    let (status, _, body) = open(&dir, "/", &[("cookie", &cookie)]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body.contains("octocat is not allowed"), "{body}");
}

/// A grant names the organisations a policy lets in and no others (decision 0014), so one signed before the policy let
/// an organisation in cannot say whether its bearer is in it: their browser signs in again, which says.
#[tokio::test]
async fn sends_someone_back_to_sign_in_once_an_organisation_their_grant_says_nothing_of_is_let_in() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["hubot"]);
    let table = std::fs::read_to_string(dir.path().join("routes.json")).unwrap();
    let mut table: serde_json::Value = serde_json::from_str(&table).unwrap();
    table["access"] = json!([{"project": "prj_shop", "allowed": ["org:acme"]}]);
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    let grant = |ago: u64| {
        let grant = PreviewGrant {
            host: HOST.to_owned(),
            project: "prj_shop".to_owned(),
            login: "octocat".to_owned(),
            github_id: None,
            groups: NamedGroups::default(),
            issued_at: NOW + 1 - ago,
            expires_at: NOW + 60_000,
            challenge: RandomTokens.digest("wbt_v"),
        };
        format!("weft_preview={}~wbt_v", grant.encode(|json| signer.sign(json)))
    };
    let older = grant(61_000);
    let (status, headers, _) = open(&dir, "/docs", &[("cookie", &older), ("accept", "text/html")]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let to = headers["location"].to_str().unwrap();
    assert!(to.starts_with("http://cp.test/v1/auth/preview?") && to.contains("&path=%2Fdocs&"), "{to}");
    // One just signed is refused here: sent back again, the browser could go round for ever.
    let fresh = grant(59_000);
    assert_eq!(
        open(&dir, "/", &[("cookie", &fresh), ("accept", "text/html")]).await.0,
        StatusCode::FORBIDDEN
    );
    // Nor is a script's request sent to a page.
    assert_eq!(open(&dir, "/api", &[("cookie", &older)]).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn sends_a_browser_to_sign_in_keeping_a_verifier_for_it() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let (status, headers, _) = open(&dir, "/docs?x=1", &[("accept", "text/html")]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = headers["location"].to_str().unwrap();
    assert!(
        location.starts_with("http://cp.test/v1/auth/preview?host=x--shop.preview.test&path=%2Fdocs%3Fx%3D1")
    );
    assert!(location.contains("&origin=http%3A%2F%2Fx--shop.preview.test"), "{location}");
    let cookie = headers["set-cookie"].to_str().unwrap();
    assert!(cookie.starts_with("weft_pending=wbt_") && cookie.contains("HttpOnly"), "{cookie}");
}

#[tokio::test]
async fn sends_a_browser_back_to_the_port_it_came_in_on() {
    // A server whose ports 80 and 443 were taken runs its router on another (install.rs, `router_port`).
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let (status, headers, _) =
        open_at(&dir, "x--shop.preview.test:8081", "/", &[("accept", "text/html")]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = headers["location"].to_str().unwrap();
    assert!(location.contains("&origin=http%3A%2F%2Fx--shop.preview.test%3A8081"), "{location}");
    let (status, _, _) = open_at(&dir, "x--shop.preview.test:80x", "/", &[("accept", "text/html")]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a port that is not one names no place to come back to");
}

#[tokio::test]
async fn keeps_a_grant_only_for_the_browser_that_asked() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &["octocat"]);
    let cookie = session(&signer, HOST, "octocat", NOW + 60_000, "wbt_mine");
    let grant = cookie.trim_start_matches("weft_preview=").split('~').next().unwrap().to_owned();
    let link = format!("/.weft/auth?grant={grant}&path=%2Fdocs");
    let (status, headers, _) = open(&dir, &link, &[("cookie", "weft_pending=wbt_mine")]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers["location"], "/docs");
    assert!(headers["set-cookie"].to_str().unwrap().starts_with("weft_preview="));
    let (status, _, body) = open(&dir, &link, &[("accept", "text/html")]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "another browser is told, never sent round again");
    assert!(body.contains("made for another browser"), "{body}");
}

#[test]
fn keeps_weft_cookies_and_the_bypass_header_from_the_app() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "cookie",
        "theme=dark; weft_preview=g~v; weft_pending=v; weft_bypass=t; id=1".parse().unwrap(),
    );
    headers.insert("x-weft-protection-bypass", "wbt_x".parse().unwrap());
    crate::admitted::strip_credentials(&mut headers);
    assert_eq!(headers["cookie"], "theme=dark; id=1");
    assert!(headers.get("x-weft-protection-bypass").is_none());
}

#[tokio::test]
async fn keeps_a_session_made_before_the_control_planes_key_changed_until_the_change_is_over() {
    let (old, new) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let dir = data(&old, &["octocat"]);
    let before = session(&old, HOST, "octocat", NOW + 60_000, "wbt_verifier");
    crate::state::tests::naming_keys(dir.path(), &[new.public_key(), old.public_key()]);
    assert_eq!(open(&dir, "/", &[("cookie", &before)]).await.0, StatusCode::OK, "made under the old key");
    let after = session(&new, HOST, "octocat", NOW + 60_000, "wbt_verifier");
    assert_eq!(open(&dir, "/", &[("cookie", &after)]).await.0, StatusCode::OK, "made under the new key");

    crate::state::tests::naming_keys(dir.path(), &[new.public_key()]);
    assert_eq!(open(&dir, "/", &[("cookie", &before)]).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(open(&dir, "/", &[("cookie", &after)]).await.0, StatusCode::OK);
}
