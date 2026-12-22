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
    change_spec(&dir, |spec| {
        spec["images"] =
            serde_json::json!({"sizes": [640], "formats": [], "remote": [], "minimum_cache_ttl": null});
    });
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

/// Changes what the build's deploy spec says.
fn change_spec(dir: &TempDir, change: impl FnOnce(&mut serde_json::Value)) {
    let spec_file = dir.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: serde_json::Value = serde_json::from_slice(&std::fs::read(&spec_file).unwrap()).unwrap();
    change(&mut spec);
    std::fs::write(&spec_file, spec.to_string()).unwrap();
}

/// Asserts that nothing at `paths` answers with the secret, whatever the browser takes.
async fn keeps_the_secret(dir: &TempDir, paths: &[&str], what: &str) {
    for path in paths {
        for asked in [&[][..], &[("accept-encoding", "gzip")][..]] {
            let (status, headers, body) = fetch(dir, path, asked).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{what}: {path} {asked:?}");
            assert!(headers.get("content-encoding").is_none(), "{what}: {path} {asked:?}");
            assert!(!body.contains("WEFT_AGENT_TOKEN"), "{what}: {path} {asked:?} served the secret");
        }
    }
}

const LEAKS: &[&str] = &["/agent.env", "/", "/missing"];

/// A folder outside the build that also holds pages, which a site would serve first.
fn secret_site(dir: &TempDir) -> std::path::PathBuf {
    let outside = secret(dir);
    for page in ["index.html", "404.html"] {
        std::fs::copy(outside.join("agent.env"), outside.join(page)).unwrap();
    }
    outside
}

#[tokio::test]
async fn refuses_an_output_directory_that_leads_out_of_the_build() {
    let dir = data();
    let outside = secret_site(&dir);
    let dist = dir.path().join(DIST);
    std::fs::remove_dir_all(&dist).unwrap();
    symlink(&outside, &dist).unwrap();
    keeps_the_secret(&dir, LEAKS, "the output directory").await;
    std::fs::remove_file(&dist).unwrap();
    symlink("/", &dist).unwrap();
    keeps_the_secret(&dir, &["/etc/hostname"], "an output directory that is the server's root").await;
}

#[tokio::test]
async fn refuses_a_folder_on_the_way_to_the_output_directory_that_leads_out_of_the_build() {
    let dir = data();
    let outside = secret_site(&dir);
    std::fs::create_dir_all(outside.join("static")).unwrap();
    std::fs::copy(outside.join("agent.env"), outside.join("static/agent.env")).unwrap();
    symlink(&outside, dir.path().join("builds/prj_1/rev_1/out")).unwrap();
    change_spec(&dir, |spec| spec["build"]["output_directory"] = "out/static".into());
    keeps_the_secret(&dir, LEAKS, "a folder on the way").await;
}

#[tokio::test]
async fn refuses_a_root_directory_that_leads_out_of_the_build() {
    let dir = data();
    let outside = secret_site(&dir);
    std::fs::create_dir_all(outside.join("dist")).unwrap();
    std::fs::copy(outside.join("agent.env"), outside.join("dist/agent.env")).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1/apps")).unwrap();
    symlink(&outside, dir.path().join("builds/prj_1/rev_1/apps/web")).unwrap();
    change_spec(&dir, |spec| spec["build"]["root_directory"] = "apps/web".into());
    keeps_the_secret(&dir, LEAKS, "the root directory's output").await;
    change_spec(&dir, |spec| spec["build"]["output_directory"] = serde_json::Value::Null);
    keeps_the_secret(&dir, LEAKS, "the root directory, served as it is").await;
}

#[tokio::test]
async fn refuses_a_build_output_whose_static_files_lead_out_of_the_build() {
    let dir = data();
    let outside = secret_site(&dir);
    let output = dir.path().join("builds/prj_1/rev_1/.vercel/output");
    std::fs::create_dir_all(&output).unwrap();
    symlink(&outside, output.join("static")).unwrap();
    change_spec(&dir, |spec| {
        spec["build"]["output_directory"] = ".vercel/output/static".into();
        spec["output"] =
            serde_json::json!({"routes": [{"Phase": "filesystem"}], "functions": [], "overrides": []});
    });
    keeps_the_secret(&dir, LEAKS, "a build output's static files").await;
}

#[tokio::test]
async fn serves_an_output_directory_that_is_a_link_to_another_folder_of_the_build() {
    let dir = data();
    let dist = dir.path().join(DIST);
    std::fs::rename(&dist, dir.path().join("builds/prj_1/rev_1/public")).unwrap();
    symlink("public", &dist).unwrap();
    assert_eq!(fetch(&dir, "/about", &[]).await.2, "about");
    assert_eq!(fetch(&dir, "/missing", &[]).await.2, "custom 404");
}
