//! Share links (decision 0020), tried the way someone holding the wrong one would.

use std::sync::Arc;

use axum::extract::Request;
use axum::http::StatusCode;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::Ed25519Signer;
use weft_adapter_fakes::ManualClock;
use weft_contracts::ShareLink;
use weft_ports::Signer;
use weft_testkit::TempDir;

use crate::{RouterState, router};

const NOW: u64 = 1_000_000;

/// A preview of `prj_shop` and its protected production, signed for by `signer`, letting share links in.
fn data(signer: &Ed25519Signer) -> TempDir {
    let dir = TempDir::new("router-share");
    write_routes(&dir, signer, &[]);
    std::fs::create_dir_all(dir.path().join("builds/prj_shop/rev_1")).unwrap();
    std::fs::write(dir.path().join("builds/prj_shop/rev_1/index.html"), "<h1>Preview</h1>").unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}}, "services": [],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_shop/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

/// The routing table, naming the share links of `prj_shop` that were `revoked` (decision 0186).
fn write_routes(dir: &TempDir, signer: &Ed25519Signer, revoked: &[&str]) {
    let routes = json!({
        "routes": [
            {"host": "x--shop.preview.test", "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
            {"host": "shop.weft.test", "project": "prj_shop", "revision": "rev_1", "environment": "production"}
        ],
        "access": [{
            "project": "prj_shop", "allowed": ["team-members", "share-links"], "protect_production": true,
            "revoked_links": revoked
        }],
        "key": signer.public_key()
    });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
}

fn link(signer: &Ed25519Signer, project: &str, expires_at: u64) -> String {
    link_named(signer, project, expires_at, None)
}

fn link_named(signer: &Ed25519Signer, project: &str, expires_at: u64, id: Option<&str>) -> String {
    let id = id.map(str::to_owned);
    let link = ShareLink {
        kind: ShareLink::KIND.to_owned(),
        project: project.to_owned(),
        issued_at: 0,
        expires_at,
        id,
    };
    link.encode(|json| signer.sign(json))
}

/// Takes `link` on `host`, then asks for `/` with whatever cookie it set: the status of that second answer.
async fn open(dir: &TempDir, host: &str, link: &str) -> StatusCode {
    match take(dir, host, link).await {
        Ok(cookie) => again(dir, host, &cookie).await,
        Err(status) => status,
    }
}

/// Takes `link` on `host`: the cookie it set, or the status it answered without one.
async fn take(dir: &TempDir, host: &str, link: &str) -> Result<String, StatusCode> {
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
    let take = Request::builder().uri(format!("/.weft/share?link={link}")).header("host", host);
    let taken = router(state).oneshot(take.body(axum::body::Body::empty()).unwrap()).await.unwrap();
    let cookie = taken.headers().get("set-cookie").and_then(|c| c.to_str().ok()).ok_or(taken.status())?;
    Ok(cookie.split(';').next().unwrap().to_owned())
}

/// Asks for `/` on `host` with `cookie`, as a browser that kept it does later, of a router reading the table now.
async fn again(dir: &TempDir, host: &str, cookie: &str) -> StatusCode {
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
    let request = Request::builder().uri("/").header("host", host).header("cookie", cookie);
    router(state).oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap().status()
}

#[tokio::test]
async fn opens_a_preview_with_its_projects_unexpired_link() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    assert_eq!(open(&dir, "x--shop.preview.test", &link(&signer, "prj_shop", NOW + 1)).await, StatusCode::OK);
}

#[tokio::test]
async fn refuses_a_link_that_ran_out_is_another_projects_or_was_signed_by_anyone_else() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let refused = [
        link(&signer, "prj_shop", NOW),
        link(&signer, "prj_blog", NOW + 1),
        link(&Ed25519Signer::ephemeral(), "prj_shop", NOW + 1),
    ];
    for refused in refused {
        assert_eq!(open(&dir, "x--shop.preview.test", &refused).await, StatusCode::UNAUTHORIZED, "{refused}");
    }
}

#[tokio::test]
async fn never_opens_a_protected_production() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let good = link(&signer, "prj_shop", NOW + 1);
    assert_eq!(open(&dir, "shop.weft.test", &good).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn opens_a_link_made_before_the_control_planes_key_changed_until_the_change_is_over() {
    let (old, new) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let dir = data(&old);
    let before = link(&old, "prj_shop", NOW + 1);
    crate::state::tests::naming_keys(dir.path(), &[new.public_key(), old.public_key()]);
    assert_eq!(open(&dir, "x--shop.preview.test", &before).await, StatusCode::OK, "made under the old key");
    let after = link(&new, "prj_shop", NOW + 1);
    assert_eq!(open(&dir, "x--shop.preview.test", &after).await, StatusCode::OK, "made under the new key");

    crate::state::tests::naming_keys(dir.path(), &[new.public_key()]);
    assert_eq!(open(&dir, "x--shop.preview.test", &before).await, StatusCode::UNAUTHORIZED);
    assert_eq!(open(&dir, "x--shop.preview.test", &after).await, StatusCode::OK);
}

#[tokio::test]
async fn refuses_a_revoked_link_in_a_browser_that_kept_it_too_and_opens_the_projects_others() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let host = "x--shop.preview.test";
    let revoked = link_named(&signer, "prj_shop", NOW + 1, Some("shl_old"));
    let kept = take(&dir, host, &revoked).await.unwrap();
    assert_eq!(again(&dir, host, &kept).await, StatusCode::OK, "before it was revoked");

    write_routes(&dir, &signer, &["shl_old"]);
    assert_ne!(again(&dir, host, &kept).await, StatusCode::OK, "kept in a cookie");
    assert_eq!(open(&dir, host, &revoked).await, StatusCode::UNAUTHORIZED, "taken afresh");
    let other = link_named(&signer, "prj_shop", NOW + 1, Some("shl_new"));
    assert_eq!(open(&dir, host, &other).await, StatusCode::OK, "another link of the project");
    // A link made before links had ids is judged by its end alone.
    assert_eq!(open(&dir, host, &link(&signer, "prj_shop", NOW + 1)).await, StatusCode::OK);
}
