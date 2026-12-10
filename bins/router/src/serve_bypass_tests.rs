//! Previews and bypass tokens: only a token of the preview's own project opens it.

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::RandomTokens;
use weft_ports::Tokens;
use weft_testkit::TempDir;

use crate::{RouterState, router};

/// A preview of `prj_shop`, a token for it and a token for `prj_blog`.
fn data() -> (TempDir, String, String) {
    let dir = TempDir::new("router-bypass");
    let (shop, blog) = (RandomTokens.issue(), RandomTokens.issue());
    let routes = json!({
        "routes": [{"host": "x--shop.preview.test", "project": "prj_shop", "revision": "rev_1", "environment": "preview"}],
        "bypass": [
            {"project": "prj_shop", "digest": RandomTokens.digest(&shop), "scope": "previews"},
            {"project": "prj_blog", "digest": RandomTokens.digest(&blog), "scope": "previews"}
        ]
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
    (dir, shop, blog)
}

async fn open(dir: &TempDir, path: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
    open_on("http", dir, path, headers).await
}

/// A request to a router serving `scheme`.
async fn open_on(
    scheme: &str,
    dir: &TempDir,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().uri(path).header("host", "x--shop.preview.test");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router(std::sync::Arc::new(RouterState::new(dir.path()).with_scheme(scheme)))
        .oneshot(request.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn opens_a_preview_with_its_projects_token() {
    let (dir, shop, _) = data();
    let (status, headers, body) = open(&dir, "/", &[("x-weft-protection-bypass", &shop)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>Preview</h1>"));
    assert!(headers.get("set-cookie").is_none(), "a cookie only when asked for");
}

#[tokio::test]
async fn refuses_no_token_a_wrong_one_another_projects_or_one_in_the_url() {
    let (dir, shop, blog) = data();
    let digest = RandomTokens.digest(&shop);
    let attempts: [(&str, Vec<(&str, &str)>); 5] = [
        ("/", vec![]),
        ("/", vec![("x-weft-protection-bypass", "wbt_guess")]),
        ("/", vec![("x-weft-protection-bypass", &blog)]),
        // The digest is not a token: a copy of the routing table opens nothing.
        ("/", vec![("x-weft-protection-bypass", &digest)]),
        (&format!("/?x-weft-protection-bypass={shop}"), vec![]),
    ];
    for (path, headers) in &attempts {
        let (status, _, body) = open(&dir, path, headers).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} {headers:?}");
        assert!(!body.contains("Preview</h1>"));
    }
}

#[tokio::test]
async fn keeps_access_in_a_cookie_when_asked() {
    let (dir, shop, _) = data();
    let asked = [("x-weft-protection-bypass", shop.as_str()), ("x-weft-set-bypass-cookie", "true")];
    let (_, headers, _) = open_on("https", &dir, "/", &asked).await;
    let cookie = headers["set-cookie"].to_str().unwrap().to_owned();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("Secure") && cookie.contains("SameSite=Lax"),
        "{cookie}"
    );
    // Over plain HTTP a browser never sends a Secure cookie back, so a router without TLS sets none.
    let (_, headers, _) = open(&dir, "/", &asked).await;
    let plain = headers["set-cookie"].to_str().unwrap().to_owned();
    assert!(plain.contains("HttpOnly") && !plain.contains("Secure"), "{plain}");
    let pair = cookie.split(';').next().unwrap().to_owned();
    let (status, _, body) = open_on("https", &dir, "/", &[("cookie", &pair)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>Preview</h1>"));
    let pair = plain.split(';').next().unwrap().to_owned();
    let (status, _, body) = open(&dir, "/", &[("cookie", &pair)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>Preview</h1>"));
    let (status, _, _) = open(&dir, "/", &[("cookie", "weft_bypass=wbt_guess")]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// `prj_shop`'s production on `shop.weft.test`, protected or not, with a token for previews only and one that
/// reaches production too.
fn production(protected: bool) -> (TempDir, String, String) {
    let (dir, previews, _) = data();
    let both = RandomTokens.issue();
    let mut routes: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("routes.json")).unwrap()).unwrap();
    routes["routes"] = json!([{"host": "shop.weft.test", "project": "prj_shop", "revision": "rev_1", "environment": "production"}]);
    routes["bypass"] = json!([
        {"project": "prj_shop", "digest": RandomTokens.digest(&previews), "scope": "previews"},
        {"project": "prj_shop", "digest": RandomTokens.digest(&both), "scope": "previews-and-production"}
    ]);
    if protected {
        routes["access"] =
            json!([{"project": "prj_shop", "allowed": ["team-members"], "protect_production": true}]);
    }
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    (dir, previews, both)
}

async fn open_production(dir: &TempDir, token: Option<&str>) -> StatusCode {
    let mut request = Request::builder().uri("/").header("host", "shop.weft.test");
    if let Some(token) = token {
        request = request.header("x-weft-protection-bypass", token);
    }
    let app = router(std::sync::Arc::new(RouterState::new(dir.path())));
    app.oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap().status()
}

#[tokio::test]
async fn keeps_a_protected_production_closed_to_a_token_for_previews() {
    let (dir, previews, both) = production(true);
    assert_eq!(open_production(&dir, None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(open_production(&dir, Some(&previews)).await, StatusCode::UNAUTHORIZED, "a previews token");
    assert_eq!(open_production(&dir, Some(&both)).await, StatusCode::OK);
    let (open, _, _) = production(false);
    assert_eq!(open_production(&open, None).await, StatusCode::OK, "production is public unless protected");
}
