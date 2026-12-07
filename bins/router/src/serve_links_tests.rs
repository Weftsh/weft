//! A build serves its own files and nothing else on the server. The router runs as the user that can read the agent's
//! settings and the server's keys, so a link a build leaves (from its repository, its build command or its app) that
//! leads out of it is refused, whatever the path, the route or the file's type; a link that stays inside is served.

use std::os::unix::fs::symlink;

use axum::http::{HeaderMap, Request};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_testkit::TempDir;

use super::tests::data;
use super::*;
use crate::router;

const DIST: &str = "builds/prj_1/rev_1/dist";

/// A secret outside the build, as `/etc/weft/agent.env` is, long enough to be gzipped and shaped like a page.
fn secret(dir: &TempDir) -> std::path::PathBuf {
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("agent.env"), format!("WEFT_AGENT_TOKEN={}", "s".repeat(4096))).unwrap();
    outside
}

async fn fetch(dir: &TempDir, path: &str, asked: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
    let app = router(Arc::new(RouterState::new(dir.path())));
    let mut request = Request::builder().uri(path).header("host", "shop.weft.test");
    for (name, value) in asked {
        request = request.header(*name, *value);
    }
    let response = app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn refuses_a_link_out_of_the_build_to_a_file_or_a_folder() {
    let dir = data();
    let outside = secret(&dir);
    let dist = dir.path().join(DIST);
    symlink(outside.join("agent.env"), dist.join("leak.txt")).unwrap();
    symlink(outside.join("agent.env"), dist.join("leak-page.html")).unwrap();
    symlink(&outside, dist.join("leaked")).unwrap();
    symlink("/", dist.join("root")).unwrap();
    for path in ["/leak.txt", "/leak-page", "/leaked/agent.env", "/root/etc/hostname"] {
        for asked in [&[][..], &[("accept-encoding", "gzip")][..]] {
            let (status, _, body) = fetch(&dir, path, asked).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path} {asked:?}");
            assert!(!body.contains("WEFT_AGENT_TOKEN"), "{path} {asked:?} served the secret");
        }
    }
}

#[tokio::test]
async fn refuses_a_not_found_page_that_leads_out_of_the_build() {
    let dir = data();
    let outside = secret(&dir);
    let page = dir.path().join(DIST).join("404.html");
    std::fs::remove_file(&page).unwrap();
    symlink(outside.join("agent.env"), &page).unwrap();
    let (status, _, body) = fetch(&dir, "/missing", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.contains("WEFT_AGENT_TOKEN"), "the 404 page served the secret");
}

#[tokio::test]
async fn refuses_an_image_that_leads_out_of_the_build() {
    let dir = data();
    let outside = secret(&dir);
    let spec_file = dir.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: serde_json::Value = serde_json::from_slice(&std::fs::read(&spec_file).unwrap()).unwrap();
    spec["images"] =
        serde_json::json!({"sizes": [640], "formats": [], "remote": [], "minimum_cache_ttl": null});
    std::fs::write(&spec_file, spec.to_string()).unwrap();
    symlink(outside.join("agent.env"), dir.path().join(DIST).join("photo.svg")).unwrap();
    std::fs::copy(outside.join("agent.env"), dir.path().join(DIST).join("plain.svg")).unwrap();
    let (status, _, body) = fetch(&dir, "/_vercel/image?url=/plain.svg&w=640", &[]).await;
    assert_eq!(status, StatusCode::OK, "the image route serves the build's own SVG: {body}");
    let (status, _, body) = fetch(&dir, "/_vercel/image?url=/photo.svg&w=640", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.contains("WEFT_AGENT_TOKEN"), "the image route served the secret");
}

#[tokio::test]
async fn serves_a_link_that_stays_inside_the_build() {
    let dir = data();
    let dist = dir.path().join(DIST);
    symlink(dist.join("about.html"), dist.join("about-us.html")).unwrap();
    symlink("app", dist.join("application")).unwrap();
    std::fs::write(dist.join("app/page.html"), "inside").unwrap();
    let (status, headers, body) = fetch(&dir, "/about-us", &[]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "about"), "{headers:?}");
    assert_eq!(fetch(&dir, "/application/page", &[]).await.2, "inside");
}
