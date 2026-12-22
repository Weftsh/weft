//! A prerendered function's fallback is read from its own build's functions and nowhere else on the server.

use std::os::unix::fs::symlink;

use weft_domain::Prerender;

use super::tests::{expiring, host, send, server};

#[tokio::test]
async fn never_answers_a_fallback_from_functions_that_lead_out_of_the_build() {
    let (upstream, _host) = host().await;
    let page = Prerender { fallback: Some("agent.env".to_owned()), ..expiring(60) };
    let (dir, _clock, state) = server(&upstream, &[("page", page)]);
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("agent.env"), "WEFT_AGENT_TOKEN=not-yours").unwrap();
    let output = dir.path().join("builds/prj_1/rev_1/.vercel/output");
    std::fs::remove_dir_all(output.join("functions")).unwrap();
    symlink(&outside, output.join("functions")).unwrap();
    let sent = send(&state, "GET", "/page", &[]).await;
    assert_eq!(sent.said(), ("MISS", "render 1 of page"), "the function answers in its place");
    // Nor when they are all the build has.
    std::fs::remove_dir(output.join("static")).unwrap();
    std::fs::remove_dir_all(dir.path().join("page-cache")).unwrap();
    assert_eq!(send(&state, "GET", "/page", &[]).await.said(), ("MISS", "render 2 of page"));
}

#[tokio::test]
async fn answers_a_fallback_beside_static_files_that_are_a_link_within_the_build() {
    let (upstream, _host) = host().await;
    let page = Prerender { fallback: Some("page.prerender-fallback.html".to_owned()), ..expiring(60) };
    let (dir, _clock, state) = server(&upstream, &[("page", page)]);
    let build = dir.path().join("builds/prj_1/rev_1");
    std::fs::rename(build.join(".vercel/output/static"), build.join("public")).unwrap();
    symlink("../../public", build.join(".vercel/output/static")).unwrap();
    assert_eq!(send(&state, "GET", "/page", &[]).await.said(), ("PRERENDER", "<h1>Soon</h1>"));
}

/// A build that renders every page on request leaves functions and no static files.
#[tokio::test]
async fn answers_a_fallback_of_a_build_with_no_static_files() {
    let (upstream, _host) = host().await;
    let page = Prerender { fallback: Some("page.prerender-fallback.html".to_owned()), ..expiring(60) };
    let (dir, _clock, state) = server(&upstream, &[("page", page)]);
    std::fs::remove_dir(dir.path().join("builds/prj_1/rev_1/.vercel/output/static")).unwrap();
    assert_eq!(send(&state, "GET", "/page", &[]).await.said(), ("PRERENDER", "<h1>Soon</h1>"));
}
