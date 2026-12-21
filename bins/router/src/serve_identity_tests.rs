//! Who opened the app (decision 0059): a person let in by GitHub sign-in is named to the app in a header the server
//! signs; a header the visitor sends is never what the app reads. Tried the way a visitor would forge one.

use std::sync::{Arc, Mutex};

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::{Ed25519Check, Ed25519Signer, IdentityKey, RandomTokens};
use weft_adapter_fakes::ManualClock;
use weft_contracts::{IDENTITY_KEY_FILE, PreviewGrant, VisitorClaims};
use weft_domain::{
    BuildOutput, ConfigKind, DeploySpec, OutputRoute, Prerender, RouteEntry, Service, ServiceKind,
};
use weft_ports::{SignatureCheck, Signer, Tokens};
use weft_testkit::TempDir;

use crate::{RouterState, router};

pub(super) const PREVIEW: &str = "x--shop.preview.test";
pub(super) const PRODUCTION: &str = "shop.weft.test";
pub(super) const NOW: u64 = 1_796_400_000_000;

/// An app that answers with the identity it was sent, every value of it, or `-`.
async fn app_saying_who() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let sent: Vec<&str> =
            request.headers().get_all("x-weft-identity").iter().filter_map(|v| v.to_str().ok()).collect();
        if sent.is_empty() { "-".to_owned() } else { sent.join(" + ") }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// shop's app on a preview that sign-in protects (octocat is on the team) and on a production that asks nobody,
/// with a bypass token for its previews.
pub(super) async fn data(signer: &Ed25519Signer, bypass: &str) -> TempDir {
    let dir = TempDir::new("router-identity");
    let routes = json!({
        "routes": [
            {"host": PREVIEW, "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
            {"host": PRODUCTION, "project": "prj_shop", "revision": "rev_1", "environment": "production"}
        ],
        "sign_in": {"url": "http://cp.test", "key": signer.public_key(), "members": ["octocat"]},
        "bypass": [{"project": "prj_shop", "digest": RandomTokens.digest(bypass), "scope": "previews"}]
    });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_shop/rev_1")).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_shop/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_shop/rev_1": app_saying_who().await}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

/// A session cookie for `login` on the preview, made the way the control plane makes one.
pub(super) fn session(signer: &Ed25519Signer, login: &str) -> String {
    let grant = PreviewGrant {
        host: PREVIEW.to_owned(),
        project: "prj_shop".to_owned(),
        login: login.to_owned(),
        github_id: None,
        groups: serde_json::from_value(json!({"orgs": ["acme"], "teams": ["acme/admins"]})).unwrap(),
        issued_at: NOW,
        expires_at: NOW + 3_600_000,
        challenge: RandomTokens.digest("wbt_verifier"),
    };
    format!("weft_preview={}~wbt_verifier", grant.encode(|json| signer.sign(json)))
}

/// What the app was told, asked of `host` with `headers`.
async fn told(dir: &TempDir, host: &str, headers: &[(&str, &str)]) -> String {
    let mut request = Request::builder().uri("/").header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW + 5_000));
    let response = router(std::sync::Arc::new(state))
        .oneshot(request.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

/// A JWT naming `login`, signed by a key that is not the server's: what a visitor can make.
fn forged(login: &str) -> String {
    let theirs = Ed25519Signer::ephemeral();
    VisitorClaims::github(login, PREVIEW, NOW).encode("theirs", |signed| theirs.sign(signed))
}

#[tokio::test]
async fn tells_the_app_who_signed_in_in_a_header_the_servers_key_checks() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &RandomTokens.issue()).await;
    let token = told(&dir, PREVIEW, &[("cookie", &session(&signer, "octocat"))]).await;
    let key = IdentityKey::kept_at(&dir.path().join(IDENTITY_KEY_FILE)).unwrap();
    let (kid, claims) = VisitorClaims::decode(&token, |signed, signature| {
        Ed25519Check.verify(&key.public_key(), signed, signature)
    })
    .unwrap_or_else(|| panic!("the server's key does not check {token}"));
    assert_eq!(kid, key.kid());
    assert_eq!(
        (claims.sub.as_str(), claims.login.as_str(), claims.aud.as_str()),
        ("github:octocat", "octocat", PREVIEW)
    );
    assert!(claims.holds(PREVIEW, NOW + 5_000) && !claims.holds(PREVIEW, NOW + 65_000), "{claims:?}");
    let json =
        String::from_utf8(weft_domain::base64url::decode(token.split('.').nth(1).unwrap()).unwrap()).unwrap();
    assert!(!json.contains("acme"), "the person's organisations and teams are not the app's: {json}");
}

#[tokio::test]
async fn replaces_a_header_a_signed_in_visitor_sends_with_its_own() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &RandomTokens.issue()).await;
    let cookie = session(&signer, "octocat");
    let token = told(&dir, PREVIEW, &[("cookie", &cookie), ("x-weft-identity", &forged("admin"))]).await;
    assert!(!token.contains('+'), "the visitor's header went on beside the server's: {token}");
    let (_, claims) = VisitorClaims::decode(&token, |_, _| true).unwrap();
    assert_eq!(claims.login, "octocat");
}

#[tokio::test]
async fn names_nobody_to_the_app_for_a_bypass_token_whatever_the_visitor_sends() {
    let (signer, bypass) = (Ed25519Signer::ephemeral(), RandomTokens.issue());
    let dir = data(&signer, &bypass).await;
    let headers = [("x-weft-protection-bypass", bypass.as_str()), ("X-Weft-Identity", &forged("admin"))];
    assert_eq!(told(&dir, PREVIEW, &headers).await, "-");
}

#[tokio::test]
async fn names_nobody_to_the_app_on_a_production_that_asks_nobody() {
    let dir = data(&Ed25519Signer::ephemeral(), &RandomTokens.issue()).await;
    let (first, second) = (forged("admin"), forged("root"));
    let headers = [("x-weft-identity", first.as_str()), ("x-weft-identity", second.as_str())];
    assert_eq!(told(&dir, PRODUCTION, &headers).await, "-", "every value a visitor sends is dropped");
}

/// Which of a build output's functions ran for octocat, signed in, asking for `path` of the preview, and who each was
/// told had: its middleware on every path, then `fn`, or the prerendered `page`, or `greeting`, whose build asks who.
async fn functions_told(path: &str) -> Vec<(String, String)> {
    let told: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let kept = Arc::clone(&told);
    let host = axum::Router::new().fallback(any(move |headers: HeaderMap| async move {
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        let who = VisitorClaims::decode(&header("x-weft-identity"), |_, _| true)
            .map_or_else(|| "nobody".to_owned(), |(_, claims)| claims.login);
        kept.lock().unwrap().push((header("x-weft-function"), who));
        [("x-middleware-next", "1")]
    }));
    tokio::spawn(async move { axum::serve(listener, host).await.unwrap() });

    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, &RandomTokens.issue()).await;
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    let command = "node .weft/function-host.mjs".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    let to = |src: &str, function: &str| {
        let (src, dest) = (src.to_owned(), Some(format!("/{function}")));
        OutputRoute::Route(RouteEntry { src, dest, ..RouteEntry::default() })
    };
    let middleware = RouteEntry {
        src: ".*".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    };
    let asks = Prerender { allow_header: Some(vec!["X-Weft-Identity".to_owned()]), ..Prerender::default() };
    spec.output = Some(BuildOutput {
        routes: vec![
            OutputRoute::Route(middleware),
            to("^/page$", "page"),
            to("^/greeting$", "greeting"),
            to("/.*", "fn"),
        ],
        functions: ["_middleware", "page", "greeting", "fn"].map(str::to_owned).to_vec(),
        prerenders: [("page".to_owned(), Prerender::default()), ("greeting".to_owned(), asks)].into(),
        ..BuildOutput::default()
    });
    let spec = serde_json::to_string(&spec).unwrap();
    std::fs::write(dir.path().join("builds/prj_shop/rev_1.deploy.json"), spec).unwrap();
    let upstreams = json!({"upstreams": {"prj_shop/rev_1": address}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();

    let request = Request::builder().uri(path).header("host", PREVIEW);
    let request = request.header("cookie", session(&signer, "octocat")).body(axum::body::Body::empty());
    let state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW + 5_000));
    let answer = router(Arc::new(state)).oneshot(request.unwrap()).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    told.lock().unwrap().clone()
}

fn pairs(told: &[(&str, &str)]) -> Vec<(String, String)> {
    told.iter().map(|(function, who)| ((*function).to_owned(), (*who).to_owned())).collect()
}

#[tokio::test]
async fn tells_a_builds_function_who_signed_in_and_never_its_middleware() {
    assert_eq!(functions_told("/").await, pairs(&[("_middleware", "nobody"), ("fn", "octocat")]));
}

#[tokio::test]
async fn renders_a_page_kept_for_everyone_for_nobody_unless_its_build_asks_who() {
    assert_eq!(functions_told("/page").await, pairs(&[("_middleware", "nobody"), ("page", "nobody")]));
    assert_eq!(
        functions_told("/greeting").await,
        pairs(&[("_middleware", "nobody"), ("greeting", "octocat")])
    );
}
