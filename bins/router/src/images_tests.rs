//! An optimised image is one its visitor may have: `/_vercel/image` asks the build for it as they would, so what its
//! redirects or its middleware keep from them at its own path is kept from them here, however the path is written.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

use axum::http::HeaderMap;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_domain::RouteEntry;
use weft_ports::ImageOptimizer;
use weft_testkit::TempDir;
use weft_testkit::image_optimizer::TINY_PNG;

use super::*;
use crate::image_work::ImageWork;
use crate::waits::OUTLASTS_A_HALT;
use crate::{RouterState, router};

/// The app: middleware that lets nobody but a member under `/private`, and functions, counted.
async fn app() -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (address, called) = (listener.local_addr().unwrap().to_string(), Arc::new(AtomicUsize::new(0)));
    let count = Arc::clone(&called);
    let app = axum::Router::new().fallback(any(move |request: Request| {
        let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-");
        let guarded = request.uri().path().starts_with("/private") && header("cookie") != "member=yes";
        let answer = match header("x-weft-function") {
            "_middleware" if guarded => (StatusCode::UNAUTHORIZED, "Members only").into_response(),
            "_middleware" => [("x-middleware-next", "1")].into_response(),
            _ => {
                count.fetch_add(1, Ordering::SeqCst);
                ([("content-type", "image/png")], TINY_PNG).into_response()
            }
        };
        std::future::ready(answer)
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, called)
}

/// A build whose `files` its static files are, optimised at 4 and 640 wide, with `change` made to its deploy.
fn build(upstream: &str, change: impl FnOnce(&mut Value)) -> TempDir {
    let dir = TempDir::new("router-images");
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let files = dir.path().join("builds/prj_1/rev_1/out");
    std::fs::create_dir_all(files.join("private")).unwrap();
    for name in ["photo.png", "0a1b2c", "private/photo.png"] {
        std::fs::write(files.join(name), TINY_PNG).unwrap();
    }
    std::fs::write(files.join("private/members.json"), "[\"ada\"]").unwrap();
    for svg in ["logo.svg", "private/logo.svg"] {
        std::fs::write(files.join(svg), "<svg/>").unwrap();
    }
    let mut spec = json!({
        "source": "Vercel", "build": {"output_directory": "out", "env": {}},
        "services": [], "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [],
        "images": {"sizes": [4, 640], "formats": ["image/webp"], "remote": [], "minimum_cache_ttl": null},
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    change(&mut spec);
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

/// A build output behind middleware that every path goes through, then its files, then a function.
fn with_middleware(spec: &mut Value) {
    let middleware = RouteEntry {
        src: "^/.*$".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    };
    let rest = RouteEntry { src: "/.*".to_owned(), dest: Some("/fn".to_owned()), ..RouteEntry::default() };
    spec["services"] = json!([{"name": "web", "command": "node .weft/function-host.mjs", "kind": "Web"}]);
    spec["output"] = serde_json::to_value(weft_domain::BuildOutput {
        routes: vec![
            weft_domain::OutputRoute::Route(middleware),
            weft_domain::OutputRoute::Phase("filesystem".to_owned()),
            weft_domain::OutputRoute::Route(rest),
        ],
        functions: vec!["fn".to_owned(), "_middleware".to_owned()],
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
        body_limits: std::collections::BTreeMap::new(),
        cancels: std::collections::BTreeSet::new(),
        bun: Vec::new(),
        overrides: Vec::new(),
    })
    .unwrap();
}

/// What `/_vercel/image` answers for `url`, 4 wide, to a visitor with `headers`.
async fn optimised(dir: &TempDir, url: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, Vec<u8>) {
    ask(&router(Arc::new(RouterState::new(dir.path()))), url, headers).await
}

async fn ask(app: &axum::Router, url: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, Vec<u8>) {
    let uri = format!("/_vercel/image?url={url}&w=4");
    let mut request = Request::builder().uri(uri).header("host", "shop.weft.test");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, response.into_body().collect().await.unwrap().to_bytes().to_vec())
}

const TAKES_WEBP: (&str, &str) = ("accept", "image/webp,*/*");

#[tokio::test]
async fn an_image_the_middleware_keeps_from_a_visitor_is_kept_from_them_here_too() {
    let (upstream, _) = app().await;
    let dir = build(&upstream, with_middleware);
    let member = [TAKES_WEBP, ("cookie", "member=yes")];
    let (status, headers, body) = optimised(&dir, "/private/photo.png", &member).await;
    assert_eq!((status, ImageFormat::sniff(&body)), (StatusCode::OK, Some(ImageFormat::Webp)));
    assert_eq!(headers["cache-control"], "private, max-age=60, must-revalidate", "kept by no shared cache");
    // Nor is one sent as it is, whose answer said nothing of who may keep it.
    let (status, headers, body) = optimised(&dir, "/private/logo.svg", &member).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, &b"<svg/>"[..]));
    assert_eq!(headers["cache-control"], "private, no-store");
    // After a member's was made and kept, as before: nobody else is given it.
    for url in
        ["/private/photo.png", "/%2570rivate/photo.png", "//private/photo.png", "/x/../private/photo.png"]
    {
        let (status, _, body) = optimised(&dir, url, &[TAKES_WEBP]).await;
        assert!(status.is_client_error() && ImageFormat::sniff(&body).is_none(), "{url}: {status}");
    }
    let (status, _, _) = optimised(&dir, "/photo.png", &[TAKES_WEBP]).await;
    assert_eq!(status, StatusCode::OK, "what it lets everyone have, everyone has");
}

#[tokio::test]
async fn an_image_behind_a_redirect_is_not_shown_past_it() {
    let dir = build("127.0.0.1:1", |spec| {
        spec["redirects"] = json!([{
            "source": "/private/(.*)", "destination": "/sign-in", "status": 307,
            "when": {"has": [], "missing": [{"field": "cookie", "key": "member", "value": null}]}
        }]);
    });
    assert_eq!(optimised(&dir, "/private/photo.png", &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(optimised(&dir, "/private/photo.png", &[("cookie", "member=yes")]).await.0, StatusCode::OK);
}

#[tokio::test]
async fn asks_a_build_for_its_files_alone_and_never_calls_its_functions() {
    let (upstream, called) = app().await;
    let dir = build(&upstream, with_middleware);
    assert_eq!(optimised(&dir, "/made/by/a/function.png", &[]).await.0, StatusCode::NOT_FOUND);
    let dir = build(&upstream, |spec| {
        spec["services"] = json!([{"name": "web", "command": "node server.js", "kind": "Web"}]);
    });
    assert_eq!(optimised(&dir, "/made/by/the/app.png", &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(called.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn serves_images_and_nothing_else_of_a_build() {
    let dir = build("127.0.0.1:1", |_| ());
    let (status, _, body) = optimised(&dir, "/private/members.json", &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", String::from_utf8_lossy(&body));
    // An image by any name is made smaller; one Weft cannot make smaller goes as it is.
    let (status, headers, _) = optimised(&dir, "/0a1b2c", &[TAKES_WEBP]).await;
    assert_eq!((status, headers["content-type"].to_str().unwrap()), (StatusCode::OK, "image/webp"));
    assert_eq!(headers["cache-control"], "public, max-age=60, must-revalidate");
    let (status, headers, body) = optimised(&dir, "/logo.svg", &[TAKES_WEBP]).await;
    assert_eq!((status, headers["content-type"].to_str().unwrap()), (StatusCode::OK, "image/svg+xml"));
    assert_eq!(body, b"<svg/>");
    assert!(!headers.contains_key("cache-control"), "anyone may have it");
}

/// Counts the images it makes, and the most it was making at once: each waits a moment for more to join it.
#[derive(Default)]
struct Counted {
    now: Mutex<usize>,
    joined: Condvar,
    most: AtomicUsize,
    made: AtomicUsize,
}

struct Counting(Arc<Counted>);

impl ImageOptimizer for Counting {
    fn optimize(&self, source: &[u8], _: u32, _: u8, _: ImageFormat) -> Result<Vec<u8>, ImageError> {
        let Self(counted) = self;
        let mut now = counted.now.lock().unwrap();
        *now += 1;
        counted.most.fetch_max(*now, Ordering::SeqCst);
        counted.joined.notify_all();
        let (mut now, _) =
            counted.joined.wait_timeout_while(now, Duration::from_millis(5), |now| *now <= 4).unwrap();
        *now -= 1;
        counted.made.fetch_add(1, Ordering::SeqCst);
        Ok(source.to_vec())
    }
}

#[tokio::test]
async fn makes_a_few_images_at_once_however_many_are_asked_for() {
    let (dir, counted) = (build("127.0.0.1:1", |_| ()), Arc::new(Counted::default()));
    let mut state = RouterState::new(dir.path()).with_images(Counting(Arc::clone(&counted)));
    state.images.wait = OUTLASTS_A_HALT;
    let app = router(Arc::new(state));
    // One photo at sixteen qualities is sixteen images, to a browser that takes no WebP.
    let asked = (1..=16).map(|q| {
        let (app, url) = (app.clone(), format!("/photo.png&q={q}"));
        tokio::spawn(async move { ask(&app, &url, &[]).await.0 })
    });
    let asked: Vec<_> = asked.collect();
    for answer in asked {
        assert_eq!(answer.await.unwrap(), StatusCode::OK, "each is made in its turn");
    }
    assert_eq!(counted.made.load(Ordering::SeqCst), 16);
    assert!(counted.most.load(Ordering::SeqCst) <= 4, "{} at once", counted.most.load(Ordering::SeqCst));
}

#[tokio::test]
async fn makes_an_image_once_however_its_path_and_a_quality_it_has_no_use_for_are_written() {
    let (dir, counted) = (build("127.0.0.1:1", |_| ()), Arc::new(Counted::default()));
    let app = router(Arc::new(RouterState::new(dir.path()).with_images(Counting(Arc::clone(&counted)))));
    let asked = ["/photo.png", "/photo.png?v=2", "/./photo.png", "/x/../photo.png", "/%2570hoto.png"];
    let asked = asked.into_iter().map(str::to_owned).chain((1..=5).map(|q| format!("/photo.png&q={q}")));
    let asked = asked.map(|url| {
        let app = app.clone();
        tokio::spawn(async move { ask(&app, &url, &[TAKES_WEBP]).await })
    });
    let asked: Vec<_> = asked.collect();
    for answer in asked {
        assert_eq!(answer.await.unwrap().0, StatusCode::OK);
    }
    assert_eq!(counted.made.load(Ordering::SeqCst), 1);
}

/// Says when it starts an image, and finishes it when told.
struct Held {
    started: Mutex<mpsc::Sender<()>>,
    finish: Mutex<mpsc::Receiver<()>>,
}

impl ImageOptimizer for Held {
    fn optimize(&self, source: &[u8], _: u32, _: u8, _: ImageFormat) -> Result<Vec<u8>, ImageError> {
        self.started.lock().unwrap().send(()).unwrap();
        self.finish.lock().unwrap().recv().unwrap();
        Ok(source.to_vec())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sends_an_image_as_it_is_while_others_take_every_turn_even_ones_nobody_waits_for_any_more() {
    let dir = build("127.0.0.1:1", |_| ());
    let ((started, starts), (finish, finished)) = (mpsc::channel(), mpsc::channel());
    let held = Held { started: Mutex::new(started), finish: Mutex::new(finished) };
    let mut state = RouterState::new(dir.path());
    state.images = ImageWork::at_once(held, 1);
    state.images.wait = Duration::ZERO;
    let app = router(Arc::new(state));
    let first = app.clone();
    let first = tokio::spawn(async move { ask(&first, "/photo.png", &[TAKES_WEBP]).await });
    tokio::task::spawn_blocking(move || starts.recv().unwrap()).await.unwrap();
    // Its visitor leaves. The image is still being made, and no other is made beside it.
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    let (status, headers, body) = ask(&app, "/private/photo.png", &[TAKES_WEBP]).await;
    assert_eq!((status, headers["content-type"].to_str().unwrap()), (StatusCode::OK, "image/png"));
    assert_eq!(body, TINY_PNG, "as large as it is");
    let (status, headers, _) = ask(&app, "/0a1b2c", &[TAKES_WEBP]).await;
    assert_eq!((status, headers["retry-after"].to_str().unwrap()), (StatusCode::SERVICE_UNAVAILABLE, "5"));
    finish.send(()).unwrap();
}
