//! A deploy that runs only workers, or names a folder that is not one of its own, serves none of its checkout: the
//! repository's source, and an image's whole filesystem beside it, are never a website.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_domain::Cron;
use weft_testkit::TempDir;

use crate::{RouterState, router};

/// A data directory whose production is a checkout of a private repository, its image's filesystem in it, built as
/// `source` with `build` settings and `services`.
fn data(source: &str, build: &Value, services: &Value) -> TempDir {
    let dir = TempDir::new("router-nothing");
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let checkout = dir.path().join("builds/prj_1/rev_1");
    for (path, text) in [
        ("index.html", "the repository's own page"),
        ("package.json", "private"),
        ("Dockerfile", "private"),
        ("src/worker.ts", "private"),
        (".git/HEAD", "private"),
        (".env", "private"),
        (".weft-image/rootfs/etc/passwd", "private"),
        ("dist/index.html", "the site"),
    ] {
        std::fs::create_dir_all(checkout.join(path).parent().unwrap()).unwrap();
        std::fs::write(checkout.join(path), text).unwrap();
    }
    let spec = json!({
        "source": source, "build": build, "services": services,
        "redirects": [{"source": "/docs", "destination": "/elsewhere", "status": 308, "when": {"has": [], "missing": []}}],
        "rewrites": [], "headers": [], "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

async fn ask(dir: &TempDir, method: &str, path: &str) -> (StatusCode, String) {
    let request = Request::builder().method(method).uri(path).header("host", "shop.weft.test");
    let app = router(Arc::new(RouterState::new(dir.path())));
    let response = app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

const SOURCE: [&str; 6] = [
    "/package.json",
    "/Dockerfile",
    "/src/worker.ts",
    "/.git/HEAD",
    "/.env",
    "/.weft-image/rootfs/etc/passwd",
];

/// Asserts that `dir`'s production answers every path of its checkout, by every method, as a host with no app.
async fn serves_nothing(dir: &TempDir, what: &str) {
    for path in SOURCE.into_iter().chain(["/", "/index.html", "/dist/index.html"]) {
        for method in ["GET", "POST"] {
            let (status, body) = ask(dir, method, path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{what}: {method} {path} answered {body}");
            assert_eq!(body, "No app is deployed at shop.weft.test.\n", "{what}: {method} {path}");
        }
    }
}

#[tokio::test]
async fn a_deploy_that_runs_only_workers_answers_as_a_host_with_no_app_and_serves_no_source() {
    let worker = json!([{"name": "worker", "command": "node worker.js", "kind": "Worker"}]);
    let image = json!({"output_directory": null, "env": {}, "dockerfile": "Dockerfile"});
    let plain = json!({"output_directory": null, "env": {}});
    let none = json!([]);
    serves_nothing(&data("Dockerfile", &image, &worker), "a worker-only Dockerfile").await;
    serves_nothing(&data("Procfile", &plain, &worker), "a Procfile of workers").await;
    serves_nothing(&data("Procfile", &plain, &none), "a Procfile of crons or a release alone").await;
    serves_nothing(&data("Platform", &plain, &worker), "a platform.json of workers").await;
    let (status, _) = ask(&data("Platform", &plain, &worker), "GET", "/docs").await;
    assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "its own redirects still answer");
}

/// `dir`'s production with `crons` too.
fn scheduled(dir: TempDir, crons: &[Cron]) -> TempDir {
    let kept = dir.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    spec["crons"] = json!(crons);
    std::fs::write(kept, spec.to_string()).unwrap();
    dir
}

/// A platform.json of `{"crons": [{"command": "node nightly.js", ...}]}` names no process: what it runs is the
/// repository's own program all the same.
#[tokio::test]
async fn a_deploy_that_runs_only_a_command_on_a_schedule_serves_no_source() {
    let plain = json!({"output_directory": null, "env": {}});
    let nightly = [Cron::command("node nightly.js", "0 3 * * *")];
    serves_nothing(&scheduled(data("Platform", &plain, &json!([])), &nightly), "a command cron alone").await;

    let page = (StatusCode::OK, "the repository's own page".to_owned());
    let named = json!({"output_directory": ".", "env": {}});
    let site = scheduled(data("Platform", &named, &json!([])), &nightly);
    assert_eq!(ask(&site, "GET", "/").await, page, "a site that names its folder keeps its nightly command");
    let asked = [Cron::path("/api/nightly", "0 3 * * *")];
    let site = scheduled(data("Vercel", &plain, &json!([])), &asked);
    assert_eq!(ask(&site, "GET", "/").await, page, "a cron that asks for a path runs nothing itself");
}

#[tokio::test]
async fn an_output_directory_that_leaves_the_project_serves_nothing_and_never_the_checkout() {
    for outside in ["../dist", "dist/../../dist", "/../dist", ".git", "dist/.git", "di\\st"] {
        let build = json!({"output_directory": outside, "env": {}});
        serves_nothing(&data("Vercel", &build, &json!([])), outside).await;
    }
}

#[tokio::test]
async fn an_output_directory_is_the_same_folder_however_it_is_written() {
    for written in ["dist", "./dist", "dist/", "/dist", "./dist//", "src/../dist"] {
        let dir = data("Vercel", &json!({"output_directory": written, "env": {}}), &json!([]));
        assert_eq!(ask(&dir, "GET", "/").await, (StatusCode::OK, "the site".to_owned()), "{written}");
        for path in SOURCE {
            let (status, body) = ask(&dir, "GET", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{written}: {path} answered {body}");
        }
    }
}

#[tokio::test]
async fn the_projects_own_folder_is_served_but_never_what_git_or_weft_keeps_in_it() {
    let worker = json!([{"name": "worker", "command": "node worker.js", "kind": "Worker"}]);
    for (written, services) in [(".", json!([])), ("./", json!([])), ("", json!([])), (".", worker)] {
        let dir = data("Platform", &json!({"output_directory": written, "env": {}}), &services);
        let page = (StatusCode::OK, "the repository's own page".to_owned());
        assert_eq!(ask(&dir, "GET", "/").await, page, "{written}");
        for path in ["/.git/HEAD", "/.env", "/.weft-image/rootfs/etc/passwd"] {
            let (status, body) = ask(&dir, "GET", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "`{written}`: {path} answered {body}");
        }
    }
}
