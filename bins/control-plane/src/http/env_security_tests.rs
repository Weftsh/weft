//! List and copy-from never carry plaintext; export emails ciphertext and returns only the one-time
//! key; cross-team copy and export are impossible (decision 0200).

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_crypto::{decode_blob_base64, decrypt_aes256_cbc_pbkdf2};
use weft_adapter_fakes::{ManualClock, MemoryMailer};
use weft_domain::{SESSION_LENGTH, TeamId};
use weft_ports::ActivityStore;

use super::app_key_tests::claimed_env_with;
use super::router;
use super::tests::{TOKEN, call, state};
use crate::state::{AppState, InMemory};

pub(super) async fn member_of(state: &AppState<InMemory>, team: &str, login: &str) -> String {
    let team = TeamId::parse(team).unwrap();
    let (login, _) = state.accounts().add_member(&team, login).await.unwrap();
    state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token
}

pub(super) fn plaintext_in(value: &Value) -> bool {
    match value {
        Value::String(s) => {
            s.contains("super-secret")
                || s.contains("other-team-secret")
                || s.contains("from-source")
                || s.contains("already-here")
        }
        Value::Array(items) => items.iter().any(plaintext_in),
        Value::Object(map) => map.iter().any(|(k, v)| {
            if k == "key" || k == "decrypt_command" {
                return false;
            }
            (k == "value" && plaintext_in(v)) || plaintext_in(v)
        }),
        _ => false,
    }
}

fn blob_in(value: &Value) -> bool {
    match value {
        Value::String(s) => s.contains("Salted__") || s.contains("BEGIN WEFT ENV ENC"),
        Value::Array(items) => items.iter().any(blob_in),
        Value::Object(map) => map.values().any(blob_in),
        _ => false,
    }
}

pub(super) async fn create_project(app: &Router, token: &str, name: &str, repo: &str) {
    let (status, _) =
        call(app, Method::POST, "/v1/projects", Some(json!({"name": name, "repo": repo})), Some(token)).await;
    assert_eq!(status, StatusCode::CREATED);
}

pub(super) async fn set_env(app: &Router, token: &str, project: &str, key: &str, value: &str) {
    let path = format!("/v1/projects/{project}/env/{key}");
    let (status, _) = call(
        app,
        Method::PUT,
        &path,
        Some(json!({"value": value, "environments": "production", "no_redeploy": true})),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn list_never_returns_plaintext_values() {
    let state = state();
    let app = router(state.clone());
    create_project(&app, TOKEN, "shop", "acme/shop").await;
    set_env(&app, TOKEN, "shop", "API_KEY", "super-secret").await;
    let (status, listed) = call(&app, Method::GET, "/v1/projects/shop/env", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert!(!plaintext_in(&listed), "list leaked a value: {listed}");
    assert_eq!(listed["variables"][0]["name"], "API_KEY");
    assert!(listed["variables"][0].get("value").is_none());
    assert!(listed["variables"][0].get("write_only").is_none());
}

#[tokio::test]
async fn reveal_route_is_gone() {
    let state = state();
    let app = router(state.clone());
    create_project(&app, TOKEN, "shop", "acme/shop").await;
    let (status, body) = call(
        &app,
        Method::POST,
        "/v1/projects/shop/env/API_KEY/reveal/production",
        Some(json!({})),
        Some(TOKEN),
    )
    .await;
    assert!(
        status == StatusCode::NOT_FOUND || status == StatusCode::METHOD_NOT_ALLOWED,
        "reveal must be gone: {status} {body}"
    );
    assert!(!plaintext_in(&body), "{body}");
}

#[tokio::test]
async fn copy_from_preview_never_returns_values() {
    let state = state();
    let app = router(state.clone());
    create_project(&app, TOKEN, "shop", "acme/shop").await;
    create_project(&app, TOKEN, "blog", "acme/blog").await;
    set_env(&app, TOKEN, "shop", "SHARED", "from-source").await;
    set_env(&app, TOKEN, "blog", "SHARED", "already-here").await;
    let (status, preview) = call(
        &app,
        Method::POST,
        "/v1/projects/blog/env/copy-from",
        Some(json!({
            "from": "shop",
            "environment": "production",
            "overwrite": true,
            "dry_run": true,
            "no_redeploy": true
        })),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert!(!plaintext_in(&preview), "preview leaked: {preview}");
    assert_eq!(preview["overwritten"], json!(["SHARED"]));
}

#[tokio::test]
async fn copy_from_cross_team_is_not_found() {
    let state = state();
    let app = router(state.clone());
    create_project(&app, TOKEN, "blog", "acme/blog").await;
    let theirs = member_of(&state, "team_other", "intruder").await;
    create_project(&app, &theirs, "other-shop", "other/shop").await;
    set_env(&app, &theirs, "other-shop", "X", "other-team-secret").await;
    let (status, refused) = call(
        &app,
        Method::POST,
        "/v1/projects/blog/env/copy-from",
        Some(json!({
            "from": "other-shop",
            "environment": "production",
            "overwrite": true,
            "no_redeploy": true
        })),
        Some(TOKEN),
    )
    .await;
    assert!(
        status == StatusCode::NOT_FOUND || status == StatusCode::FORBIDDEN,
        "cross-team copy must fail: {status} {refused}"
    );
    assert!(!plaintext_in(&refused), "{refused}");
}

/// A control plane that sends mail, on a clock the test moves, with the project `shop` and its variable.
pub(super) async fn mailing_shop() -> (Router, AppState<InMemory>, MemoryMailer, Arc<ManualClock>) {
    let (mailer, clock) = (MemoryMailer::default(), Arc::new(ManualClock::at(1_000_000)));
    let mut state = state().with_mailer(mailer.clone());
    state.clock = clock.clone();
    let app = router(state.clone());
    create_project(&app, TOKEN, "shop", "acme/shop").await;
    set_env(&app, TOKEN, "shop", "API_KEY", "super-secret").await;
    (app, state, mailer, clock)
}

/// `address` named by the first team and confirmed, now.
pub(super) async fn confirm_alert(
    app: &Router,
    state: &AppState<InMemory>,
    mailer: &MemoryMailer,
    address: &str,
) {
    let (status, added) =
        call(app, Method::POST, "/v1/alerts", Some(json!({"address": address})), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    let asks = |m: &weft_domain::Mail| m.to.as_str() == address && m.text.contains("/alerts/confirm?token=");
    let confirm_mail = mailer.sent().into_iter().rev().find(asks).unwrap();
    let confirm_token =
        confirm_mail.text.split_once("/alerts/confirm?token=").unwrap().1.split_whitespace().next().unwrap();
    state.alerts().confirm(confirm_token).await.unwrap();
}

#[tokio::test]
async fn export_emails_ciphertext_returns_key_only_and_openssl_round_trips() {
    let (app, state, mailer, clock) = mailing_shop().await;
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    clock.advance(SESSION_LENGTH);

    let before = mailer.sent().len();
    let (status, exported) = call(
        &app,
        Method::POST,
        "/v1/projects/shop/env/export",
        Some(json!({"environment": "production"})),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{exported}");
    assert!(!plaintext_in(&exported), "export HTTP leaked plaintext: {exported}");
    assert!(!blob_in(&exported), "export HTTP leaked ciphertext blob: {exported}");
    let key = exported["key"].as_str().unwrap();
    assert!(key.len() >= 32);
    assert!(exported["decrypt_command"].as_str().unwrap().contains("openssl enc -d"));
    assert_eq!(exported["variable_count"], 1);
    assert_eq!(exported["filename"], "shop-production.env.enc");

    let export_mail = mailer
        .sent()
        .into_iter()
        .skip(before)
        .find(|m| m.text.contains("BEGIN WEFT ENV ENC"))
        .expect("export mail");
    assert!(!export_mail.text.contains(key), "email must never contain the one-time key");
    assert!(!export_mail.text.contains("super-secret"), "email must never contain plaintext values");
    let b64 = export_mail
        .text
        .split("-----BEGIN WEFT ENV ENC-----")
        .nth(1)
        .and_then(|rest| rest.split("-----END WEFT ENV ENC-----").next())
        .expect("base64 block")
        .trim();
    let blob = decode_blob_base64(b64).expect("base64");
    let plain = String::from_utf8(decrypt_aes256_cbc_pbkdf2(&blob, key).expect("decrypt")).unwrap();
    assert!(plain.contains("API_KEY=super-secret"), "round-trip failed: {plain}");
}

#[tokio::test]
async fn export_is_rate_limited_and_audit_logged() {
    let (app, state, mailer, clock) = mailing_shop().await;
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    clock.advance(SESSION_LENGTH);
    for n in 0..20 {
        let (status, body) = call(
            &app,
            Method::POST,
            "/v1/projects/shop/env/export",
            Some(json!({"environment": "production"})),
            Some(TOKEN),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "export {n}: {body}");
    }
    let (status, limited) = call(
        &app,
        Method::POST,
        "/v1/projects/shop/env/export",
        Some(json!({"environment": "production"})),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{limited}");
    assert!(!plaintext_in(&limited), "{limited}");
    let trail = state.activity.recent(&TeamId::first(), 40).await.unwrap();
    assert!(
        trail.iter().any(|e| e.what.starts_with("env.export ") && e.done && !e.what.contains("super-secret")),
        "export must be audit-logged without values: {trail:?}"
    );
}

#[tokio::test]
async fn export_cross_team_is_not_found() {
    let mailer = MemoryMailer::default();
    let state = state().with_mailer(mailer);
    let app = router(state.clone());
    create_project(&app, TOKEN, "shop", "acme/shop").await;
    let theirs = member_of(&state, "team_other", "intruder").await;
    let (status, body) = call(
        &app,
        Method::POST,
        "/v1/projects/shop/env/export",
        Some(json!({"environment": "production"})),
        Some(&theirs),
    )
    .await;
    assert!(
        status == StatusCode::NOT_FOUND || status == StatusCode::FORBIDDEN,
        "cross-team export must fail: {status} {body}"
    );
    assert!(!plaintext_in(&body), "{body}");
    assert!(!blob_in(&body), "{body}");
}

/// What one team spends of its exports is its own, and an export refused for want of a relay or an address costs
/// nothing.
#[tokio::test]
async fn one_team_s_exports_leave_another_s_alone_and_a_refused_one_is_not_counted() {
    let (app, state, mailer, clock) = mailing_shop().await;
    let theirs = member_of(&state, "team_other", "intruder").await;
    create_project(&app, &theirs, "their-shop", "other/shop").await;
    let asked = || Some(json!({"environment": "production"}));
    for _ in 0..25 {
        let path = "/v1/projects/their-shop/env/export";
        let (status, refused) = call(&app, Method::POST, path, asked(), Some(&theirs)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "no confirmed address: {refused}");
        let path = "/v1/projects/shop/env/export";
        assert_eq!(call(&app, Method::POST, path, asked(), Some(TOKEN)).await.0, StatusCode::BAD_REQUEST);
    }
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    clock.advance(SESSION_LENGTH);
    let path = "/v1/projects/shop/env/export";
    let (status, exported) = call(&app, Method::POST, path, asked(), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{exported}");
}

/// Whoever can push a branch decides what its preview's build runs, so all the build is handed is theirs to read.
#[tokio::test]
async fn a_previews_build_is_handed_nothing_of_a_variable_production_alone_has() {
    for (branch, reads) in [("main", true), ("feature/login", false)] {
        let (_, env) = claimed_env_with(state(), branch, &[("LIVE_KEY", "super-secret", "production")]).await;
        assert_eq!(env["LIVE_KEY"] == "super-secret", reads, "{branch}: {env}");
        let said = env.to_string();
        assert_eq!(said.contains("LIVE_KEY") || said.contains("super-secret"), reads, "{branch}: {env}");
    }
}
