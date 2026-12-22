//! A folder uploaded to deploy, for a team with no bucket (decision 0096): made, its archive taken once and only as
//! it was made, deployed once, handed to the server that builds it and to no other team's, and gone once its build has
//! ended or the sweep finds it stale.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{FakeBuckets, ManualClock};
use weft_ports::{ObjectStore, UploadStore};

use super::tests::{AGENT_TOKEN, TOKEN, agent, authed, call, state};
use super::*;

const ARCHIVE: &[u8] = b"a folder, packed";

fn digest(bytes: &[u8]) -> String {
    weft_adapter_crypto::sha256_hex(bytes)
}

/// Sends `bytes` raw, as the CLI sends an archive, with `token`.
async fn raw(app: &Router, method: Method, path: &str, bytes: &[u8], token: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/gzip")
        .body(Body::from(bytes.to_vec()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (status, response.into_body().collect().await.unwrap().to_bytes().to_vec())
}

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

/// A control plane with `shop` and its clock.
async fn plane() -> (Router, super::tests::State, Arc<ManualClock>) {
    let mut state = state();
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    (app, state, clock)
}

/// An upload of `ARCHIVE` for `shop`, made with `token`: its id and where to send it.
async fn made(app: &Router, token: &str) -> (String, String) {
    let body = json!({"bytes": ARCHIVE.len().to_string(), "sha256": digest(ARCHIVE)});
    let (status, upload) =
        call(app, Method::POST, "/v1/projects/shop/uploads", Some(body), Some(token)).await;
    assert_eq!(status, StatusCode::CREATED, "{upload}");
    (upload["id"].as_str().unwrap().to_owned(), upload["url"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn deploys_a_folder_the_control_plane_holds_and_lets_it_go_once_its_build_has_ended() {
    let (app, state, _) = plane().await;
    let body = json!({"bytes": ARCHIVE.len(), "sha256": digest(ARCHIVE)});
    let (status, upload) = authed(&app, Method::POST, "/v1/projects/shop/uploads", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{upload}");
    let id = upload["id"].as_str().unwrap();
    assert_eq!(upload["place"], "control-plane");
    assert_eq!((upload["method"].as_str(), upload["bytes"].as_u64()), (Some("PUT"), Some(16)));
    assert_eq!(upload["url"], format!("/v1/projects/shop/uploads/{id}"));
    assert_eq!(upload["expires_at"], 1_000 + 15 * 60 * 1_000);
    let url = upload["url"].as_str().unwrap();
    let (status, taken) = raw(&app, Method::PUT, url, ARCHIVE, TOKEN).await;
    assert_eq!((status, json_of(&taken)), (StatusCode::OK, json!({"id": id, "bytes": 16})));
    let (status, again) = raw(&app, Method::PUT, url, ARCHIVE, TOKEN).await;
    assert_eq!(status, StatusCode::CONFLICT, "taken once: {}", json_of(&again));
    let deploy = json!({"upload": id});
    let (status, started) =
        authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(deploy.clone())).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["branch"], "main");
    let (status, twice) = authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(deploy)).await;
    assert_eq!(status, StatusCode::CONFLICT, "one upload is one deploy: {twice}");
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let work = &claimed["job"]["work"];
    assert_eq!(work["revision"], started["id"]);
    assert_eq!(work["commit"], Value::Null, "{work}");
    let fetch = format!("/v1/agent/uploads/{id}");
    assert_eq!(work["upload"], json!({"url": fetch, "bytes": 16, "sha256": digest(ARCHIVE)}));
    let (status, fetched) = raw(&app, Method::GET, &fetch, b"", AGENT_TOKEN).await;
    assert_eq!((status, fetched.as_slice()), (StatusCode::OK, ARCHIVE));
    let (status, refused) = raw(&app, Method::GET, &fetch, b"", TOKEN).await;
    assert_ne!(status, StatusCode::OK, "only a server fetches it: {}", json_of(&refused));
    let job = claimed["job"]["id"].as_str().unwrap();
    let report = json!({"server": "srv_1", "succeeded": true});
    assert_eq!(agent(&app, &format!("/v1/agent/jobs/{job}/report"), report).await.0, StatusCode::OK);
    let (status, gone) = raw(&app, Method::GET, &fetch, b"", AGENT_TOKEN).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(json_of(&gone)["message"].as_str().unwrap().contains("deploy the folder again"));
    assert_eq!(state.uploads.list(&weft_domain::TeamId::first()).await.unwrap(), []);
}

#[tokio::test]
async fn takes_an_archive_only_as_it_was_made_and_deploys_only_a_whole_one() {
    let (app, _, _) = plane().await;
    let (id, url) = made(&app, TOKEN).await;
    let (status, early) =
        authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(json!({"upload": id}))).await;
    assert_eq!(
        (status, early["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "not arrived: {early}"
    );
    for wrong in [&b"a folder, packet"[..], b"a folder"] {
        let (status, refused) = raw(&app, Method::PUT, &url, wrong, TOKEN).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{}", json_of(&refused));
    }
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let elsewhere = url.replace("/shop/", "/blog/");
    let (status, _) = raw(&app, Method::PUT, &elsewhere, ARCHIVE, TOKEN).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another project's");
    assert_eq!(raw(&app, Method::PUT, &url, ARCHIVE, TOKEN).await.0, StatusCode::OK);
    let both = json!({"upload": id, "commit": "0123456789abcdef0123456789abcdef01234567"});
    let (status, refused) = authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(both)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    let (status, refused) =
        authed(&app, Method::POST, "/v1/projects/blog/deployments", Some(json!({"upload": id}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another project's: {refused}");
    let bad = json!({"bytes": "lots", "sha256": digest(ARCHIVE)});
    let (status, _) = authed(&app, Method::POST, "/v1/projects/shop/uploads", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let large = json!({"bytes": 104_857_601, "sha256": digest(ARCHIVE)});
    let (status, refused) = authed(&app, Method::POST, "/v1/projects/shop/uploads", Some(large)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
}

#[tokio::test]
async fn an_agent_token_for_previews_sends_and_deploys_a_folder_as_a_preview_and_never_production() {
    let (app, _, _) = plane().await;
    let (_, token) =
        authed(&app, Method::POST, "/v1/tokens", Some(json!({"name": "claude", "project": "shop"}))).await;
    let token = token["token"].as_str().unwrap().to_owned();
    let (id, url) = made(&app, &token).await;
    assert_eq!(raw(&app, Method::PUT, &url, ARCHIVE, &token).await.0, StatusCode::OK);
    let production = json!({"upload": id});
    let (status, refused) =
        call(&app, Method::POST, "/v1/projects/shop/deployments", Some(production), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let preview = json!({"upload": id, "branch": "feature/login"});
    let (status, started) =
        call(&app, Method::POST, "/v1/projects/shop/deployments", Some(preview), Some(&token)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let body = json!({"bytes": "16", "sha256": digest(ARCHIVE)});
    let (status, _) = call(&app, Method::POST, "/v1/projects/blog/uploads", Some(body), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "another project");
}

#[tokio::test]
async fn the_sweep_lets_go_of_an_upload_nobody_deployed_after_an_hour() {
    let (app, state, clock) = plane().await;
    let (_, url) = made(&app, TOKEN).await;
    raw(&app, Method::PUT, &url, ARCHIVE, TOKEN).await;
    clock.advance(Duration::from_secs(59 * 60));
    assert_eq!(crate::upload_sweep::sweep(&state).await, 0);
    clock.advance(Duration::from_secs(60));
    assert_eq!(crate::upload_sweep::sweep(&state).await, 1);
    assert_eq!(state.uploads.list(&weft_domain::TeamId::first()).await.unwrap(), []);
}

/// The build of a deleted project never says it ended, and the URL a folder is sent to works for 15 minutes, so an
/// archive may even arrive once its project is gone.
#[tokio::test]
async fn a_deleted_projects_folder_leaves_the_teams_bucket_whenever_it_arrives() {
    let buckets = Arc::new(FakeBuckets::default());
    let bucket = buckets.make("acme-weft", "AKIAACME", "s3cr3t-acme");
    let (_, state, clock) = plane().await;
    let state = state.with_buckets(buckets);
    let app = router(state.clone());
    let storage = json!({"endpoint": "https://s3.eu-central-1.amazonaws.com", "region": "eu-central-1",
        "bucket": "acme-weft", "access_key_id": "AKIAACME", "secret_access_key": "s3cr3t-acme"});
    assert_eq!(authed(&app, Method::PUT, "/v1/storage", Some(storage)).await.0, StatusCode::OK);
    let (id, _) = made(&app, TOKEN).await;
    let team = weft_domain::TeamId::first();
    let key = state.uploads.list(&team).await.unwrap()[0].key();
    bucket.put(&key, ARCHIVE.to_vec()).await.unwrap();
    let (status, started) =
        authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(json!({"upload": id}))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");

    let (status, gone) = authed(&app, Method::DELETE, "/v1/projects/shop", None).await;
    assert_eq!(status, StatusCode::OK, "{gone}");
    assert!(bucket.list("uploads/").await.unwrap().is_empty(), "it goes with its project");
    bucket.put(&key, ARCHIVE.to_vec()).await.unwrap();
    clock.advance(Duration::from_secs(60 * 60));
    assert_eq!(crate::upload_sweep::sweep(&state).await, 1);
    assert!(bucket.list("uploads/").await.unwrap().is_empty(), "and one that came after it, within the hour");
    assert_eq!(state.uploads.list(&team).await.unwrap(), []);
}
