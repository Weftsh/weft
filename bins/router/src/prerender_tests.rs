//! A build output's prerendered functions, through the router: what is kept, what is rendered, and who skips it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::any;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_fakes::ManualClock;
use weft_domain::{
    BuildOutput, ConfigKind, DeploySpec, OutputRoute, Prerender, RouteEntry, Service, ServiceKind, Transform,
    TransformKey, TransformOp, TransformScope,
};
use weft_testkit::TempDir;

use crate::{RouterState, router};

pub(super) const TOKEN: &str = "a-bypass-token-of-at-least-32-characters";

/// Stands in for the function host: counts its renders, takes 200 ms over each, and says which it was.
#[derive(Default)]
pub(super) struct Host {
    renders: AtomicUsize,
    /// The status it answers with; none set, 200.
    status: AtomicU16,
    /// What each render was asked: its method, path and headers.
    pub(super) asked: Mutex<Vec<(String, String, HeaderMap)>>,
}

pub(super) async fn host() -> (String, Arc<Host>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (address, host) = (listener.local_addr().unwrap().to_string(), Arc::new(Host::default()));
    let serving = Arc::clone(&host);
    let app = axum::Router::new().fallback(any(move |request: Request| {
        let host = Arc::clone(&serving);
        async move {
            let n = host.renders.fetch_add(1, Ordering::SeqCst) + 1;
            tokio::time::sleep(Duration::from_millis(200)).await;
            let function = request.headers().get("x-weft-function").unwrap().to_str().unwrap().to_owned();
            let asked = (request.method().to_string(), request.uri().to_string(), request.headers().clone());
            host.asked.lock().unwrap().push(asked);
            let status = match host.status.load(Ordering::SeqCst) {
                0 => StatusCode::OK,
                status => StatusCode::from_u16(status).unwrap(),
            };
            let headers = [("set-cookie", "session=one-visitors"), ("content-type", "text/html")];
            (status, headers, format!("render {n} of {function}"))
        }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, host)
}

/// A server running one build output whose functions `blog`, `data` and `page` are prerendered as `prerenders` say.
pub(super) fn server(
    upstream: &str,
    prerenders: &[(&str, Prerender)],
) -> (TempDir, Arc<ManualClock>, Arc<RouterState>) {
    let dir = TempDir::new("router-prerender");
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.build.output_directory = Some(".vercel/output/static".into());
    let command = "node .weft/function-host.mjs".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    let names = ["blog", "data", "page"];
    let mut routes = vec![OutputRoute::Route(sveltekits_first_route())];
    routes.extend(names.map(|name| {
        let (src, dest) = (format!("^/{name}$"), Some(format!("/{name}")));
        OutputRoute::Route(RouteEntry { src, dest, ..RouteEntry::default() })
    }));
    // As SvelteKit's Vercel adapter routes every page of an ISR route to one function: by the query it adds.
    let (src, dest) = ("^(/posts/[^/]+?)$".to_owned(), Some("/blog?__pathname=$1".to_owned()));
    routes.push(OutputRoute::Route(RouteEntry { src, dest, ..RouteEntry::default() }));
    let prerenders: BTreeMap<String, Prerender> =
        prerenders.iter().map(|(name, prerender)| ((*name).to_owned(), prerender.clone())).collect();
    spec.output = Some(BuildOutput {
        routes,
        functions: names.map(str::to_owned).to_vec(),
        overrides: Vec::new(),
        time_limits: BTreeMap::new(),
        prerenders,
        bun: Vec::new(),
    });
    let routes = json!({"routes": [
        {"host": "kit.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let output = dir.path().join("builds/prj_1/rev_1/.vercel/output");
    std::fs::create_dir_all(output.join("static")).unwrap();
    std::fs::create_dir_all(output.join("functions")).unwrap();
    std::fs::write(output.join("functions/page.prerender-fallback.html"), "<h1>Soon</h1>").unwrap();
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), serde_json::to_string(&spec).unwrap())
        .unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    // From the wall's time, which a fallback is aged by (when its build was kept).
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    let clock = Arc::new(ManualClock::at(u64::try_from(wall.as_millis()).unwrap()));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    (dir, clock, state)
}

/// SvelteKit's Vercel adapter's first route, which takes a visitor's own `__pathname` away, and two transforms more:
/// one of the request's headers and one of the response's.
fn sveltekits_first_route() -> RouteEntry {
    let transform = |scope, op, key: &str, args: &[&str]| Transform {
        env: Vec::new(),
        scope,
        op,
        key: Some(TransformKey::Named(key.to_owned())),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        fallback: false,
    };
    let transforms = vec![
        transform(TransformScope::RequestQuery, TransformOp::Delete, "__pathname", &[]),
        transform(TransformScope::RequestHeaders, TransformOp::Set, "x-kit-route", &["isr"]),
        transform(TransformScope::ResponseHeaders, TransformOp::Set, "x-served-by", &["kit"]),
    ];
    RouteEntry { src: ".*".to_owned(), continue_after: true, transforms, ..RouteEntry::default() }
}

/// What the router answers `method path`, with `headers`: its status, `x-vercel-cache`, `Age` and body.
pub(super) async fn send(
    state: &Arc<RouterState>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> Sent {
    let mut request = Request::builder().method(method).uri(path).header("host", "kit.weft.test");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router(Arc::clone(state)).oneshot(request.body(axum::body::Body::empty()).unwrap()).await;
    let (parts, body) = response.unwrap().into_parts();
    let header = |name: &str| parts.headers.get(name).map(|v| v.to_str().unwrap().to_owned());
    let (status, cache, age, cookie) =
        (parts.status, header("x-vercel-cache"), header("age"), header("set-cookie"));
    let served = header("x-served-by");
    let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    Sent { status, cache, age, cookie, served, body: String::from_utf8(body.to_vec()).unwrap() }
}

#[derive(Debug)]
pub(super) struct Sent {
    status: StatusCode,
    cache: Option<String>,
    age: Option<String>,
    cookie: Option<String>,
    /// What the route's transform of the response put on it.
    served: Option<String>,
    body: String,
}

impl Sent {
    pub(super) fn said(&self) -> (&str, &str) {
        (self.cache.as_deref().unwrap_or("-"), self.body.as_str())
    }
}

/// Waits until the host has rendered `n` times.
async fn rendered(host: &Host, n: usize) {
    for _ in 0..500 {
        if host.renders.load(Ordering::SeqCst) >= n && host.asked.lock().unwrap().len() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the host rendered {} times, not {n}", host.renders.load(Ordering::SeqCst));
}

pub(super) fn expiring(seconds: u64) -> Prerender {
    Prerender { expiration: Some(seconds), ..Prerender::default() }
}

pub(super) fn digest(token: &str) -> String {
    use weft_ports::Tokens;
    weft_adapter_crypto::RandomTokens.digest(token).trim_start_matches("sha256:").to_owned()
}

#[tokio::test]
async fn keeps_an_answer_and_renders_it_again_behind_it_once_it_expires() {
    let (upstream, host) = host().await;
    let (_dir, clock, state) = server(&upstream, &[("blog", expiring(60))]);
    assert_eq!(send(&state, "GET", "/blog", &[]).await.said(), ("MISS", "render 1 of blog"));
    clock.advance(Duration::from_secs(30));
    let sent = send(&state, "GET", "/blog", &[]).await;
    assert_eq!((sent.said(), sent.age.as_deref()), (("HIT", "render 1 of blog"), Some("30")));
    clock.advance(Duration::from_secs(31));
    assert_eq!(send(&state, "GET", "/blog", &[]).await.said(), ("STALE", "render 1 of blog"));
    rendered(&host, 2).await;
    for _ in 0..50 {
        if send(&state, "GET", "/blog", &[]).await.said() == ("HIT", "render 2 of blog") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the render behind the stale answer was not kept");
}

#[tokio::test]
async fn a_crowd_that_finds_a_page_missing_renders_it_once() {
    let (upstream, host) = host().await;
    let (_dir, _clock, state) = server(&upstream, &[("blog", expiring(60))]);
    let crowd: Vec<_> = (0..20)
        .map(|_| {
            let state = Arc::clone(&state);
            tokio::spawn(async move { send(&state, "GET", "/blog", &[]).await })
        })
        .collect();
    for visitor in crowd {
        assert_eq!(visitor.await.unwrap().body, "render 1 of blog");
    }
    assert_eq!(host.renders.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_kept_answer_is_never_compressed_for_one_visitor_nor_carries_their_cookie() {
    let (upstream, host) = host().await;
    let (_dir, _clock, state) = server(&upstream, &[("blog", expiring(60))]);
    let first =
        send(&state, "GET", "/blog", &[("accept-encoding", "gzip"), ("cookie", "session=mine")]).await;
    assert_eq!(first.cookie, None, "the cookie the render set is no one's to keep");
    let asked = host.asked.lock().unwrap()[0].2.clone();
    assert!(asked.get("accept-encoding").is_none(), "{asked:?}");
    let second = send(&state, "GET", "/blog", &[]).await;
    assert_eq!((second.said(), second.cookie.as_deref()), (("HIT", "render 1 of blog"), None));
}

#[tokio::test]
async fn the_bypass_cookie_skips_the_cache_and_a_wrong_one_does_not() {
    let (upstream, host) = host().await;
    let prerender = Prerender { bypass_digest: Some(digest(TOKEN)), ..expiring(60) };
    let (_dir, _clock, state) = server(&upstream, &[("blog", prerender)]);
    let draft = format!("__prerender_bypass={TOKEN}");
    assert_eq!(
        send(&state, "GET", "/blog", &[("cookie", &draft)]).await.said(),
        ("BYPASS", "render 1 of blog")
    );
    assert_eq!(
        send(&state, "GET", "/blog", &[("cookie", &draft)]).await.said(),
        ("BYPASS", "render 2 of blog")
    );
    let wrong = format!("__prerender_bypass={TOKEN}x");
    assert_eq!(
        send(&state, "GET", "/blog", &[("cookie", &wrong)]).await.said(),
        ("MISS", "render 3 of blog")
    );
    assert_eq!(send(&state, "GET", "/blog", &[("cookie", &wrong)]).await.said(), ("HIT", "render 3 of blog"));
    assert_eq!(host.renders.load(Ordering::SeqCst), 3, "what a draft rendered was never kept");
}

#[tokio::test]
async fn the_revalidate_header_renders_the_answer_again_now() {
    let (upstream, host) = host().await;
    let prerender = Prerender { bypass_digest: Some(digest(TOKEN)), ..expiring(3_600) };
    let (_dir, _clock, state) = server(&upstream, &[("blog", prerender)]);
    assert_eq!(send(&state, "GET", "/blog", &[]).await.said(), ("MISS", "render 1 of blog"));
    let wrong =
        send(&state, "HEAD", "/blog", &[("x-prerender-revalidate", "not-the-token-but-long-enough-to-be")]);
    assert_eq!(wrong.await.said(), ("HIT", ""));
    let sent = send(&state, "HEAD", "/blog", &[("x-prerender-revalidate", TOKEN)]).await;
    assert_eq!(sent.said(), ("REVALIDATED", ""), "a HEAD is answered with no body");
    assert_eq!(host.asked.lock().unwrap()[1].0, "GET", "and rendered as a GET, so the kept answer is whole");
    assert_eq!(send(&state, "GET", "/blog", &[]).await.said(), ("HIT", "render 2 of blog"));
    assert!(
        host.asked
            .lock()
            .unwrap()
            .iter()
            .all(|(_, _, headers)| headers.get("x-prerender-revalidate").is_none())
    );
}

#[tokio::test]
async fn keeps_an_answer_by_its_allowed_query_and_passes_the_query_only_when_told() {
    let (upstream, host) = host().await;
    let kept = Prerender { allow_query: Some(vec!["page".to_owned()]), ..expiring(60) };
    let passed = Prerender { pass_query: true, ..kept.clone() };
    let (_dir, _clock, state) = server(&upstream, &[("blog", kept), ("data", passed)]);
    assert_eq!(send(&state, "GET", "/blog?page=1&utm=a", &[]).await.said(), ("MISS", "render 1 of blog"));
    assert_eq!(send(&state, "GET", "/blog?utm=b&page=1", &[]).await.said(), ("HIT", "render 1 of blog"));
    assert_eq!(send(&state, "GET", "/blog?page=2", &[]).await.said(), ("MISS", "render 2 of blog"));
    send(&state, "GET", "/data?page=3&utm=c", &[]).await;
    let paths: Vec<String> = host.asked.lock().unwrap().iter().map(|(_, path, _)| path.clone()).collect();
    assert_eq!(paths, ["/blog", "/blog", "/data?page=3"]);
}

#[tokio::test]
async fn a_member_that_expired_marks_its_group_stale_and_the_group_settles() {
    let (upstream, host) = host().await;
    let blog = Prerender { group: Some(1), ..expiring(60) };
    let data = Prerender { group: Some(1), ..expiring(3_600) };
    let (_dir, clock, state) = server(&upstream, &[("blog", blog), ("data", data)]);
    send(&state, "GET", "/blog", &[]).await;
    send(&state, "GET", "/data", &[]).await;
    clock.advance(Duration::from_secs(61));
    assert_eq!(send(&state, "GET", "/blog", &[]).await.cache.as_deref(), Some("STALE"));
    rendered(&host, 3).await;
    let mut marked = None;
    for _ in 0..50 {
        let sent = send(&state, "GET", "/data", &[]).await;
        if sent.cache.as_deref() == Some("STALE") {
            marked = Some(sent);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(marked.expect("data marked stale").body, "render 2 of data");
    rendered(&host, 4).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        send(&state, "GET", "/blog", &[]).await.said(),
        ("HIT", "render 3 of blog"),
        "a mark's render marks none"
    );
    assert_eq!(host.renders.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn answers_the_fallback_first_and_renders_once_it_expires() {
    let (upstream, host) = host().await;
    let page = Prerender { fallback: Some("page.prerender-fallback.html".to_owned()), ..expiring(60) };
    let (_dir, clock, state) = server(&upstream, &[("page", page)]);
    assert_eq!(send(&state, "GET", "/page", &[]).await.said(), ("PRERENDER", "<h1>Soon</h1>"));
    assert_eq!(host.renders.load(Ordering::SeqCst), 0);
    clock.advance(Duration::from_secs(61));
    assert_eq!(send(&state, "GET", "/page", &[]).await.said(), ("STALE", "<h1>Soon</h1>"));
    rendered(&host, 1).await;
}

#[tokio::test]
async fn an_answer_not_kept_leaves_the_last_one_kept() {
    let (upstream, host) = host().await;
    let (_dir, clock, state) =
        server(&upstream, &[("blog", Prerender { stale_expiration: Some(120), ..expiring(60) })]);
    send(&state, "GET", "/blog", &[]).await;
    host.status.store(500, Ordering::SeqCst);
    clock.advance(Duration::from_secs(121));
    let sent = send(&state, "GET", "/blog", &[]).await;
    assert_eq!((sent.status, sent.said()), (StatusCode::INTERNAL_SERVER_ERROR, ("MISS", "render 2 of blog")));
    host.status.store(0, Ordering::SeqCst);
    clock.advance(Duration::from_secs(1));
    let sent = send(&state, "GET", "/blog", &[]).await;
    assert_eq!(
        sent.said(),
        ("MISS", "render 3 of blog"),
        "past staleExpiration, the visitor waits for a render"
    );
    assert_eq!(
        send(&state, "POST", "/blog", &[]).await.said(),
        ("-", "render 4 of blog"),
        "a POST is never kept"
    );
}

/// SvelteKit's Vercel adapter routes every page of an ISR route to one function, naming the page in the query its
/// route adds (`?__pathname=$1`), which `allowQuery` keeps its answers by; a visitor's own parameter wins a clash,
/// as Vercel merges them.
#[tokio::test]
async fn pages_routed_to_one_function_are_kept_apart_by_the_query_their_route_adds() {
    let (address, host) = host().await;
    let allowed = Some(vec!["__pathname".to_owned(), "page".to_owned()]);
    let isr = Prerender { allow_query: allowed, pass_query: true, ..expiring(60) };
    let (_dir, _clock, state) = server(&address, &[("blog", isr)]);
    assert_eq!(send(&state, "GET", "/posts/a", &[]).await.said(), ("MISS", "render 1 of blog"));
    assert_eq!(send(&state, "GET", "/posts/b", &[]).await.said(), ("MISS", "render 2 of blog"));
    assert_eq!(send(&state, "GET", "/posts/a?page=2", &[]).await.said(), ("MISS", "render 3 of blog"));
    assert_eq!(send(&state, "GET", "/posts/a", &[]).await.said(), ("HIT", "render 1 of blog"));
    let asked: Vec<String> = host.asked.lock().unwrap().iter().map(|(_, uri, _)| uri.clone()).collect();
    let told = [
        "/posts/a?__pathname=/posts/a",
        "/posts/b?__pathname=/posts/b",
        "/posts/a?__pathname=/posts/a&page=2",
    ];
    assert_eq!(asked, told);
}

/// A visitor's own `__pathname`, however it is written, never picks the page that is rendered or kept: SvelteKit's first
/// route takes it away before the ISR route adds its own (decision 0149).
#[tokio::test]
async fn a_visitors_own_pathname_never_picks_the_page_kept_or_rendered() {
    let (address, host) = host().await;
    let isr =
        Prerender { allow_query: Some(vec!["__pathname".to_owned()]), pass_query: true, ..expiring(60) };
    let (_dir, _clock, state) = server(&address, &[("blog", isr)]);
    let first = send(&state, "GET", "/posts/a", &[]).await;
    assert_eq!((first.said(), first.served.as_deref()), (("MISS", "render 1 of blog"), Some("kit")));
    let forged = send(&state, "GET", "/posts/b?__pathname=/posts/a", &[]).await;
    assert_eq!(forged.said(), ("MISS", "render 2 of blog"), "not /posts/a's page");
    let encoded = send(&state, "GET", "/posts/a?%5F%5Fpathname=/posts/b", &[]).await;
    assert_eq!((encoded.said(), encoded.served.as_deref()), (("HIT", "render 1 of blog"), Some("kit")));
    let asked = host.asked.lock().unwrap().clone();
    let uris: Vec<&str> = asked.iter().map(|(_, uri, _)| uri.as_str()).collect();
    assert_eq!(uris, ["/posts/a?__pathname=/posts/a", "/posts/b?__pathname=/posts/b"]);
    assert!(asked.iter().all(|(_, _, headers)| headers.get("x-kit-route").is_some_and(|v| v == "isr")));
}
