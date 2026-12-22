//! A project's whole log (decision 0085), asked for the way its owner would and the ways anyone else might.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::Ed25519Signer;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{AgentLogLine, Kept, ROUTER_GRANT_MS, RouterGrant, ShareLink, WHOLE_LOG_DIR};
use weft_domain::Timestamp;
use weft_ports::Signer;
use weft_testkit::TempDir;

use crate::{RouterState, router};

const NOW: u64 = 1_796_220_185_000;

fn line(at: u64, process: &str, text: &str) -> String {
    let line = AgentLogLine {
        project: "prj_shop".to_owned(),
        revision: "rev_1".to_owned(),
        process: process.to_owned(),
        at,
        text: text.to_owned(),
    };
    serde_json::to_string(&line).unwrap()
}

/// `prj_shop` routed on its production host and a preview, and `prj_blog` on its own, with `prj_shop`'s whole log in
/// two files (and a line in the second that is not one of the agent's).
fn data(signer: &Ed25519Signer) -> TempDir {
    let dir = TempDir::new("router-whole-log");
    let routes = json!({
        "routes": [
            {"host": "shop.weft.test", "project": "prj_shop", "revision": "rev_1", "environment": "production"},
            {"host": "x--shop.preview.test", "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
            {"host": "blog.weft.test", "project": "prj_blog", "revision": "rev_1", "environment": "production"}
        ],
        "key": signer.public_key()
    });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let logs = dir.path().join(WHOLE_LOG_DIR).join("prj_shop");
    std::fs::create_dir_all(&logs).unwrap();
    let first = [line(NOW - 3_000, "build", "npm install"), line(NOW - 2_000, "build", "built")].join("\n");
    std::fs::write(logs.join(format!("{}.jsonl", NOW - 3_000)), first + "\n").unwrap();
    let second = [line(NOW - 1_000, "web", "listening on 3000"), "not a line".to_owned()].join("\n");
    std::fs::write(logs.join(format!("{}.jsonl", NOW - 1_000)), second + "\n").unwrap();
    dir
}

fn grant(signer: &Ed25519Signer, project: &str, host: &str, issued_at: u64) -> String {
    RouterGrant::new(Kept::Logs, project, host, Timestamp::from_millis(issued_at))
        .encode(|json| signer.sign(json))
}

async fn ask(dir: &TempDir, method: Method, host: &str, grant: &str) -> Response {
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
    let request =
        Request::builder().method(method).uri(format!("/.weft/logs?grant={grant}")).header("host", host);
    router(state).oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap()
}

async fn text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn answers_the_whole_log_oldest_first_to_a_grant_for_this_host() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let response =
        ask(&dir, Method::GET, "Shop.Weft.Test", &grant(&signer, "prj_shop", "shop.weft.test", NOW)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers["content-type"], "text/plain; charset=utf-8");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["content-security-policy"], "sandbox");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(
        text(response).await,
        "2026-12-02T14:03:02.000Z build npm install\n\
         2026-12-02T14:03:03.000Z build built\n\
         2026-12-02T14:03:04.000Z web listening on 3000\n"
    );
    // On its preview's host too, to a grant for that host.
    let preview = grant(&signer, "prj_shop", "x--shop.preview.test", NOW);
    assert_eq!(ask(&dir, Method::GET, "x--shop.preview.test", &preview).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn answers_a_head_with_no_body_and_nothing_but_get_or_head() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let good = grant(&signer, "prj_shop", "shop.weft.test", NOW);
    let head = ask(&dir, Method::HEAD, "shop.weft.test", &good).await;
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(text(head).await, "");
    let post = ask(&dir, Method::POST, "shop.weft.test", &good).await;
    assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn opens_nothing_to_a_grant_run_out_changed_signed_by_anyone_else_or_for_another_host() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let good = grant(&signer, "prj_shop", "shop.weft.test", NOW);
    let (json, signature) = good.split_once('.').unwrap();
    let mut changed = json.to_owned().into_bytes();
    changed[10] = if changed[10] == b'0' { b'1' } else { b'0' };
    let changed = format!("{}.{signature}", String::from_utf8(changed).unwrap());
    let share = ShareLink {
        kind: ShareLink::KIND.to_owned(),
        project: "prj_shop".to_owned(),
        issued_at: NOW,
        expires_at: NOW + 60_000,
        id: None,
    }
    .encode(|json| signer.sign(json));
    let refused = [
        ("ran out", "shop.weft.test", grant(&signer, "prj_shop", "shop.weft.test", NOW - ROUTER_GRANT_MS)),
        ("changed", "shop.weft.test", changed),
        (
            "another signer",
            "shop.weft.test",
            grant(&Ed25519Signer::ephemeral(), "prj_shop", "shop.weft.test", NOW),
        ),
        ("another host's", "x--shop.preview.test", good.clone()),
        ("a share link", "shop.weft.test", share),
        ("no grant", "shop.weft.test", String::new()),
    ];
    for (what, host, grant) in refused {
        let response = ask(&dir, Method::GET, host, &grant).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{what}");
        assert_eq!(text(response).await, "No such log here.\n", "{what}");
    }
}

#[tokio::test]
async fn opens_no_other_projects_log_and_nothing_for_a_project_with_none_here() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    // A grant for the blog's host that names the shop: the host routes the blog, so it opens nothing.
    let crossed = grant(&signer, "prj_shop", "blog.weft.test", NOW);
    assert_eq!(ask(&dir, Method::GET, "blog.weft.test", &crossed).await.status(), StatusCode::NOT_FOUND);
    // The blog's own grant, but the blog printed nothing here.
    let blog = grant(&signer, "prj_blog", "blog.weft.test", NOW);
    let response = ask(&dir, Method::GET, "blog.weft.test", &blog).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(text(response).await, "No such log here.\n");
    // A host this server does not route.
    let elsewhere = grant(&signer, "prj_shop", "other.weft.test", NOW);
    assert_eq!(ask(&dir, Method::GET, "other.weft.test", &elsewhere).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reads_no_link_in_the_projects_folder() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let secret = dir.path().join("secret.jsonl");
    std::fs::write(&secret, line(NOW - 500, "web", "a line of another folder's") + "\n").unwrap();
    let logs = dir.path().join(WHOLE_LOG_DIR).join("prj_shop");
    std::os::unix::fs::symlink(&secret, logs.join(format!("{}.jsonl", NOW - 500))).unwrap();
    let response =
        ask(&dir, Method::GET, "shop.weft.test", &grant(&signer, "prj_shop", "shop.weft.test", NOW)).await;
    let body = text(response).await;
    assert!(body.contains("listening on 3000"), "{body}");
    assert!(!body.contains("another folder"), "{body}");
}

#[tokio::test]
async fn opens_to_a_grant_made_before_the_control_planes_key_changed_until_the_change_is_over() {
    let (old, new) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let dir = data(&old);
    let before = grant(&old, "prj_shop", "shop.weft.test", NOW);
    let after = grant(&new, "prj_shop", "shop.weft.test", NOW);
    crate::state::tests::naming_keys(dir.path(), &[new.public_key(), old.public_key()]);
    assert_eq!(
        ask(&dir, Method::GET, "shop.weft.test", &before).await.status(),
        StatusCode::OK,
        "the old key"
    );
    assert_eq!(
        ask(&dir, Method::GET, "shop.weft.test", &after).await.status(),
        StatusCode::OK,
        "the new key"
    );

    crate::state::tests::naming_keys(dir.path(), &[new.public_key()]);
    assert_eq!(ask(&dir, Method::GET, "shop.weft.test", &before).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(ask(&dir, Method::GET, "shop.weft.test", &after).await.status(), StatusCode::OK);
}

/// `data`, with a log of `prj_shop`'s of some `pieces` pieces more than wait for a reader, and a static site for `prj_blog`.
fn long(signer: &Ed25519Signer, pieces: usize) -> (TempDir, usize) {
    let dir = data(signer);
    let line = line(NOW, "web", &"x".repeat(1_000)) + "\n";
    let lines = pieces * 64;
    let file = dir.path().join(WHOLE_LOG_DIR).join("prj_shop").join(format!("{NOW}.jsonl"));
    std::fs::write(file, line.repeat(lines)).unwrap();
    let builds = dir.path().join("builds/prj_blog");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    std::fs::write(builds.join("rev_1/index.html"), "<h1>blog</h1>").unwrap();
    let spec = json!({
        "source": "Vercel", "build": {"output_directory": null, "env": {}}, "services": [], "redirects": [],
        "rewrites": [], "headers": [], "url_style": {"clean_urls": true, "trailing_slash": null}, "crons": [],
        "functions": [], "images": null, "warnings": [],
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}}
    });
    std::fs::write(builds.join("rev_1.deploy.json"), spec.to_string()).unwrap();
    (dir, lines + 3)
}

/// Asks `state`'s router for `prj_shop`'s whole log.
async fn open(state: &Arc<RouterState>, signer: &Ed25519Signer) -> Response {
    let uri = format!("/.weft/logs?grant={}", grant(signer, "prj_shop", "shop.weft.test", NOW));
    let request = Request::builder().uri(uri).header("host", "shop.weft.test");
    router(Arc::clone(state)).oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap()
}

/// How many read a whole log now, once that is `wanted`, or after a second of waiting for it.
async fn readers(state: &RouterState, wanted: usize) -> usize {
    let now = || state.whole_logs.reading.lock().unwrap().values().sum::<usize>();
    for _ in 0..1_000 {
        if now() == wanted {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    now()
}

/// Someone who opened a log and read none of it held one of the threads every file is served from, for as long as
/// the connection stayed open: a few hundred of them, all with one good grant, and no app on the server had a page.
#[test]
fn someone_who_opens_a_log_and_reads_none_of_it_holds_no_thread_files_are_served_from() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let served = runtime.block_on(async {
        let signer = Ed25519Signer::ephemeral();
        let (dir, _) = long(&signer, 12);
        let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
        let unread = open(&state, &signer).await;
        let blog = Request::builder().uri("/").header("host", "blog.weft.test");
        let blog = router(Arc::clone(&state)).oneshot(blog.body(axum::body::Body::empty()).unwrap());
        let served = tokio::time::timeout(Duration::from_secs(2), blog).await;
        drop(unread);
        served.map(|page| page.unwrap().status())
    });
    runtime.shutdown_background();
    assert_eq!(served.ok(), Some(StatusCode::OK));
}

#[tokio::test]
async fn gives_all_of_a_long_log_to_someone_who_reads_it_slowly() {
    let signer = Ed25519Signer::ephemeral();
    let (dir, lines) = long(&signer, 45);
    let mut state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW));
    // Longer in all than any one piece may be left: the limit is on a pause, never on the whole answer.
    state.whole_logs.taken_within = Duration::from_millis(400);
    let state = Arc::new(state);
    let (mut body, mut read) = (open(&state, &signer).await.into_body(), 0);
    while let Some(piece) = body.frame().await {
        read += piece.unwrap().into_data().unwrap().iter().filter(|byte| **byte == b'\n').count();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(read, lines);
    assert_eq!(readers(&state, 0).await, 0);
}

#[tokio::test]
async fn lets_go_of_a_reader_who_stops_and_never_passes_the_part_it_read_for_the_whole() {
    let signer = Ed25519Signer::ephemeral();
    let (dir, lines) = long(&signer, 12);
    let mut state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW));
    state.whole_logs.taken_within = Duration::from_millis(20);
    let state = Arc::new(state);
    let stopped = open(&state, &signer).await;
    assert_eq!(readers(&state, 0).await, 0, "let go of, its connection still open");
    let cut = axum::body::to_bytes(stopped.into_body(), usize::MAX).await;
    assert!(cut.is_err(), "it is told the rest is missing");
    let again = text(open(&state, &signer).await).await;
    assert_eq!(again.lines().count(), lines, "and may read it again");
}

#[tokio::test]
async fn as_many_as_eight_read_a_projects_log_at_a_time_and_the_next_is_asked_to_come_back() {
    let signer = Ed25519Signer::ephemeral();
    let (dir, _) = long(&signer, 12);
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
    let mut open_now = Vec::new();
    for _ in 0..8 {
        open_now.push(open(&state, &signer).await);
    }
    assert!(open_now.iter().all(|response| response.status() == StatusCode::OK));
    let ninth = open(&state, &signer).await;
    assert_eq!(ninth.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ninth.headers()["retry-after"], "60");
    open_now.pop();
    assert_eq!(readers(&state, 7).await, 7, "one that leaves makes room at once");
    assert_eq!(open(&state, &signer).await.status(), StatusCode::OK);
}
