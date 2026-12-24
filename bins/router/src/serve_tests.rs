use axum::http::{HeaderMap, Request};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_testkit::TempDir;

use super::*;
use crate::router;

/// A data directory as the agent leaves it: routes.json, one production build and its deploy spec.
pub(super) fn data() -> TempDir {
    let dir = TempDir::new("router");
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"},
        {"host": "main--shop.preview.test", "project": "prj_1", "revision": "rev_1", "environment": "preview"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let build = dir.path().join("builds/prj_1/rev_1/dist");
    std::fs::create_dir_all(build.join("app")).unwrap();
    for (path, text) in [
        ("index.html", "<h1>home</h1>"),
        ("about.html", "about"),
        ("404.html", "custom 404"),
        ("app.js", "js"),
    ] {
        std::fs::write(build.join(path), text).unwrap();
    }
    std::fs::write(dir.path().join("builds/prj_1/rev_1/secret.txt"), "outside dist").unwrap();
    let spec = json!({
        "source": "Vercel",
        "build": {"output_directory": "dist", "env": {}},
        "services": [],
        "redirects": [{"source": "/old/:slug", "destination": "/new/:slug", "status": 308, "when": {"has": [], "missing": []}}],
        "rewrites": [{"source": "/dashboard/(.*)", "destination": "/index.html", "when": {"has": [], "missing": []}}],
        "headers": [{"source": "/(.*)", "headers": [["X-Frame-Options", "DENY"]], "when": {"has": [], "missing": []}}],
        "url_style": {"clean_urls": true, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

async fn get(dir: &TempDir, method: &str, host: &str, path: &str) -> (StatusCode, HeaderMap, String) {
    let app = router(Arc::new(RouterState::new(dir.path())));
    let request =
        Request::builder().method(method).uri(path).header("host", host).body(Body::empty()).unwrap();
    let response = app.oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn serves_a_production_build_with_its_headers() {
    let dir = data();
    let (status, headers, body) = get(&dir, "GET", "shop.weft.test:8080", "/").await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>home</h1>"));
    assert_eq!(headers["content-type"], "text/html; charset=utf-8");
    assert_eq!(headers["x-frame-options"], "DENY");
    assert_eq!(
        get(&dir, "GET", "shop.weft.test", "/app.js").await.1["content-type"],
        "text/javascript; charset=utf-8"
    );
}

#[tokio::test]
async fn follows_the_builds_own_routes() {
    let dir = data();
    let (status, headers, _) = get(&dir, "GET", "shop.weft.test", "/old/hello").await;
    assert_eq!(
        (status, headers["location"].to_str().unwrap()),
        (StatusCode::PERMANENT_REDIRECT, "/new/hello")
    );
    assert_eq!(get(&dir, "GET", "shop.weft.test", "/dashboard/settings").await.2, "<h1>home</h1>");
    assert_eq!(get(&dir, "GET", "shop.weft.test", "/about").await.2, "about", "clean URLs");
}

#[tokio::test]
async fn redirects_html_and_index_paths_to_their_clean_urls() {
    let dir = data();
    for (path, location) in [("/about.html", "/about"), ("/index.html", "/"), ("/index", "/")] {
        let (status, headers, _) = get(&dir, "GET", "shop.weft.test", path).await;
        assert_eq!(
            (status, headers["location"].to_str().unwrap()),
            (StatusCode::PERMANENT_REDIRECT, location)
        );
        assert_eq!(headers["x-frame-options"], "DENY", "a redirect still carries the build's headers");
    }
}

#[tokio::test]
async fn answers_missing_pages_with_the_builds_404() {
    let dir = data();
    let (status, _, body) = get(&dir, "GET", "shop.weft.test", "/nope").await;
    assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "custom 404"));
}

#[tokio::test]
async fn never_serves_files_outside_the_output_directory() {
    let dir = data();
    for path in ["/../secret.txt", "/%2e%2e/secret.txt"] {
        let (status, _, body) = get(&dir, "GET", "shop.weft.test", path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert!(!body.contains("outside dist"));
    }
}

#[tokio::test]
async fn refuses_a_preview_to_whoever_has_no_session_or_token() {
    let (status, _, body) = get(&data(), "GET", "main--shop.preview.test", "/").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.contains("sign in with GitHub") && body.contains("x-weft-protection-bypass"), "{body}");
}

#[tokio::test]
async fn says_when_no_app_is_at_a_host_and_answers_only_get_and_head() {
    let dir = data();
    assert_eq!(get(&dir, "GET", "elsewhere.test", "/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&dir, "POST", "shop.weft.test", "/").await.0, StatusCode::METHOD_NOT_ALLOWED);
    let (status, _, body) = get(&dir, "HEAD", "shop.weft.test", "/").await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, ""));
}

#[tokio::test]
async fn picks_up_a_new_routing_table_without_a_restart() {
    let dir = data();
    let state = Arc::new(RouterState::new(dir.path()));
    assert!(state.match_route("blog.weft.test", false).is_err());
    std::thread::sleep(std::time::Duration::from_millis(20));
    let routes = json!({"routes": [{"host": "blog.weft.test", "project": "prj_2", "revision": "rev_9", "environment": "production"}]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    assert_eq!(
        state.match_route("blog.weft.test", false).ok().map(|(r, _, _)| r.revision),
        Some("rev_9".to_owned())
    );
}

/// A build with no output directory is served from its checkout, which also holds the clone's `.git` and
/// whatever else the repository has: none of what Vercel never uploads may be served.
#[tokio::test]
async fn never_serves_version_control_or_secrets_from_a_checkout() {
    let dir = data();
    let routes = json!({"routes": [
        {"host": "plain.weft.test", "project": "prj_2", "revision": "rev_2", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let checkout = dir.path().join("builds/prj_2/rev_2");
    for (path, text) in [
        ("index.html", "home"),
        (".git/config", "[remote] url = secret"),
        (".git/HEAD", "ref: refs/heads/main"),
        (".env", "API_KEY=secret"),
        (".env.production", "API_KEY=secret"),
        (".env.local", "API_KEY=secret"),
        ("node_modules/x/index.js", "secret"),
        ("docs/.gitignore", "secret"),
        (".well-known/security.txt", "contact"),
    ] {
        std::fs::create_dir_all(checkout.join(path).parent().unwrap()).unwrap();
        std::fs::write(checkout.join(path), text).unwrap();
    }
    let spec = json!({
        "source": "Detected", "build": {"output_directory": null, "env": {}}, "services": [],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_2/rev_2.deploy.json"), spec.to_string()).unwrap();
    for path in [
        "/.git/config",
        "/.git/HEAD",
        "/.git/",
        "/.env",
        "/.env.production",
        "/.env.local",
        "/%2egit/config",
        "/node_modules/x/index.js",
        "/docs/.gitignore",
    ] {
        let (status, _, body) = get(&dir, "GET", "plain.weft.test", path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert!(!body.contains("secret"), "{path}: {body}");
    }
    assert_eq!(get(&dir, "GET", "plain.weft.test", "/").await.2, "home");
    assert_eq!(get(&dir, "GET", "plain.weft.test", "/.well-known/security.txt").await.2, "contact");
}

#[tokio::test]
async fn never_shows_a_visitor_where_a_missing_build_would_be_on_disk() {
    let dir = data();
    std::fs::remove_file(dir.path().join("builds/prj_1/rev_1.deploy.json")).unwrap();
    let (status, _, body) = get(&dir, "GET", "shop.weft.test", "/").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(!body.contains(&*dir.path().to_string_lossy()) && !body.contains("deploy.json"), "{body}");
}

#[tokio::test]
async fn counts_each_answer_for_a_build_in_its_minute_for_the_agent() {
    let dir = data();
    let at = 29_413_440 * 60_000 + 5_000;
    let state = Arc::new(RouterState::new(dir.path()).with_clock(weft_adapter_fakes::ManualClock::at(at)));
    for (host, path) in [
        ("shop.weft.test", "/"),
        ("shop.weft.test", "/about"),
        ("shop.weft.test", "/nowhere"),
        ("unknown.weft.test", "/"),
    ] {
        let request = Request::builder().uri(path).header("host", host).body(Body::empty()).unwrap();
        let response = router(Arc::clone(&state)).oneshot(request).await.unwrap();
        response.into_body().collect().await.unwrap();
    }
    state.report_load(at + 1_000).unwrap();
    let report: weft_contracts::RouterLoad =
        serde_json::from_slice(&std::fs::read(dir.path().join("load.json")).unwrap()).unwrap();
    assert_eq!(report.version.as_deref(), Some(weft_contracts::VERSION), "the release that serves, said");
    let [minute] = report.minutes.as_slice() else { panic!("one app, one minute: {:?}", report.minutes) };
    assert_eq!((minute.app.as_str(), minute.minute), ("prj_1/rev_1", at - 5_000));
    let totals = minute.totals;
    assert_eq!(
        (totals.requests, totals.ok, totals.client_errors),
        (3, 2, 1),
        "a host nobody deployed is no app's"
    );
    let sent = "<h1>home</h1>".len() + "about".len() + "custom 404".len();
    assert_eq!(totals.bytes_out, sent as u64);
    assert!(totals.p95_us > 0);
}
