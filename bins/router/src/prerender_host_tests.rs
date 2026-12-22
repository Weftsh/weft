//! A page rendered once for everyone is rendered for nobody in particular: once for each host it is asked at, and told
//! nothing of the visitor who had it made. The project here answers at `kit.weft.test` and at `www.example.com`.

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, Request};
use axum::http::HeaderMap;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_contracts::{AgentAnswer, AgentCommand};
use weft_domain::Prerender;
use weft_testkit::TempDir;

use super::tests::{TOKEN, digest, expiring, server};
use crate::lifecycle::AgentLink;
use crate::{RouterState, router};

const KIT: &str = "kit.weft.test";
const OWN: &str = "www.example.com";

/// What each render was told, in turn.
type Told = Arc<Mutex<Vec<HeaderMap>>>;

/// A project of two names whose functions answer with how many renders there have been and the host each was for.
async fn project(prerenders: &[(&str, Prerender)]) -> (TempDir, Arc<RouterState>, Told) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (address, told) = (listener.local_addr().unwrap().to_string(), Told::default());
    let keeps = Arc::clone(&told);
    let app = axum::Router::new().fallback(any(move |headers: HeaderMap| async move {
        let host = headers["host"].to_str().unwrap().to_owned();
        let mut told = keeps.lock().unwrap();
        told.push(headers);
        format!("{} at {host}", told.len())
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (dir, clock, _) = server(&address, prerenders);
    let named =
        |host| json!({"host": host, "project": "prj_1", "revision": "rev_1", "environment": "production"});
    let routes = json!({ "routes": [named(KIT), named(OWN)] });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let state = Arc::new(RouterState::new(dir.path()).with_clock(clock));
    (dir, state, told)
}

/// How a page was found, and the page.
async fn ask(state: &Arc<RouterState>, host: &str, path: &str, headers: &[(&str, &str)]) -> (String, String) {
    let mut request = Request::builder().uri(path).header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(std::net::SocketAddr::from(([198, 51, 100, 7], 5_000))));
    let (parts, body) = router(Arc::clone(state)).oneshot(request).await.unwrap().into_parts();
    let found = parts.headers.get("x-vercel-cache").map_or("-", |found| found.to_str().unwrap()).to_owned();
    (found, String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap())
}

fn said(found: &str, page: &str) -> (String, String) {
    (found.to_owned(), page.to_owned())
}

#[tokio::test]
async fn keeps_a_page_for_each_host_it_is_asked_at() {
    let (_dir, state, _) = project(&[("blog", expiring(60))]).await;
    assert_eq!(ask(&state, KIT, "/blog", &[]).await, said("MISS", "1 at kit.weft.test"));
    assert_eq!(ask(&state, OWN, "/blog", &[]).await, said("MISS", "2 at www.example.com"));
    assert_eq!(ask(&state, KIT, "/blog", &[]).await, said("HIT", "1 at kit.weft.test"));
    assert_eq!(ask(&state, OWN, "/blog", &[]).await, said("HIT", "2 at www.example.com"));
    // Written another way, it is the same host: a browser leaves its scheme's own port out.
    assert_eq!(ask(&state, "WWW.example.com:80", "/blog", &[]).await, said("HIT", "2 at www.example.com"));
    // One nobody comes by is told apart, and makes no page of its own for whoever makes up the next.
    for _ in 0..2 {
        let (found, _) = ask(&state, "www.example.com:4444", "/blog", &[]).await;
        assert_eq!(found, "BYPASS");
    }
}

/// An app that asks for a page to be rendered again, by the one of its names it knows, means the page.
#[tokio::test]
async fn a_revalidation_at_one_host_is_for_the_page_at_them_all() {
    let revalidated = |prerender| Prerender { bypass_digest: Some(digest(TOKEN)), ..prerender };
    let fallback = Some("page.prerender-fallback.html".to_owned());
    let prerenders = [
        ("blog", revalidated(Prerender::default())),
        ("page", revalidated(Prerender { fallback, ..Prerender::default() })),
    ];
    let (_dir, state, _) = project(&prerenders).await;
    ask(&state, KIT, "/blog", &[]).await;
    ask(&state, OWN, "/blog", &[]).await;
    let token = [("x-prerender-revalidate", TOKEN)];
    assert_eq!(ask(&state, KIT, "/blog", &token).await, said("REVALIDATED", "3 at kit.weft.test"));
    assert_eq!(ask(&state, OWN, "/blog", &[]).await, said("MISS", "4 at www.example.com"));
    assert_eq!(ask(&state, KIT, "/blog", &[]).await, said("HIT", "3 at kit.weft.test"));
    // The page its build left is older than one rendered since, wherever that was.
    assert_eq!(ask(&state, OWN, "/page", &[]).await, said("PRERENDER", "<h1>Soon</h1>"));
    assert_eq!(ask(&state, KIT, "/page", &token).await, said("REVALIDATED", "5 at kit.weft.test"));
    assert_eq!(ask(&state, OWN, "/page", &[]).await, said("MISS", "6 at www.example.com"));
}

#[tokio::test]
async fn a_page_kept_for_everyone_is_told_nothing_of_the_visitor_who_had_it_made() {
    let (_dir, state, told) = project(&[("blog", expiring(60))]).await;
    let first = [
        ("cookie", "session=theirs"),
        ("authorization", "Bearer theirs"),
        ("accept", "application/json"),
        ("accept-language", "da"),
        ("user-agent", "Theirs/1.0"),
        ("referer", "https://mail.example.com/inbox/7"),
        ("x-theme", "dark"),
        ("x-forwarded-host", "evil.example"),
        ("x-kit-route", "theirs"),
    ];
    assert_eq!(ask(&state, KIT, "/blog", &first).await.0, "MISS");
    assert_eq!(ask(&state, KIT, "/blog", &[("accept-language", "en")]).await.0, "HIT");
    let told = told.lock().unwrap().first().cloned().unwrap();
    let mut told: Vec<(&str, &str)> =
        told.iter().map(|(name, value)| (name.as_str(), value.to_str().unwrap())).collect();
    told.sort_unstable();
    assert_eq!(
        told,
        [
            ("accept", "text/html,*/*;q=0.8"),
            ("host", KIT),
            ("user-agent", "Mozilla/5.0 (compatible; weft-prerender)"),
            ("x-forwarded-host", KIT),
            ("x-forwarded-port", "80"),
            ("x-forwarded-proto", "http"),
            // What the build's own route sets, whatever the visitor sent by that name.
            ("x-kit-route", "isr"),
            ("x-weft-function", "blog"),
        ]
    );
}

#[tokio::test]
async fn a_header_the_build_asks_for_is_told_and_is_what_the_page_is_kept_by() {
    let asks = Prerender { allow_header: Some(vec!["Accept-Language".to_owned()]), ..expiring(60) };
    let (_dir, state, told) = project(&[("blog", asks)]).await;
    let danish = [("accept-language", "da"), ("cookie", "session=theirs")];
    assert_eq!(ask(&state, KIT, "/blog", &danish).await.0, "MISS");
    assert_eq!(ask(&state, KIT, "/blog", &[("accept-language", "en")]).await.0, "MISS");
    assert_eq!(
        ask(&state, KIT, "/blog", &[("accept-language", "da")]).await,
        said("HIT", "1 at kit.weft.test")
    );
    let told = told.lock().unwrap().iter().map(|told| told["accept-language"].clone()).collect::<Vec<_>>();
    assert_eq!(told, ["da", "en"]);
}

/// An agent whose one app sleeps until it is asked to wake it.
struct Asleep(std::path::PathBuf, String);

impl AgentLink for Asleep {
    fn send(
        &self,
        command: AgentCommand,
    ) -> Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>> {
        Box::pin(async move {
            match command {
                AgentCommand::Hello { .. } => {
                    Ok(AgentAnswer::Hello { frozen: vec!["prj_1/rev_1".to_owned()] })
                }
                AgentCommand::Wake { .. } => {
                    std::fs::write(&self.0, &self.1).unwrap();
                    Ok(AgentAnswer::Done)
                }
                other => panic!("not asked for here: {other:?}"),
            }
        })
    }
}

/// Decision 0055: the check wakes nothing, so there is no page for it to have rendered, only what the router says of an
/// app asleep, which was kept as the page for every visitor after it.
#[tokio::test]
async fn an_uptime_check_of_an_app_asleep_leaves_no_page_behind() {
    let (dir, _, _) = project(&[("blog", expiring(60))]).await;
    let upstreams = dir.path().join("upstreams.json");
    let awake = std::fs::read_to_string(&upstreams).unwrap();
    std::fs::write(&upstreams, json!({"upstreams": {}}).to_string()).unwrap();
    let state = Arc::new(RouterState::new(dir.path()).with_agent(Asleep(upstreams, awake)));
    state.say_hello().await;
    let check = [("user-agent", weft_domain::UPTIME_USER_AGENT)];
    let (found, page) = ask(&state, KIT, "/blog", &check).await;
    assert_eq!((found.as_str(), page.contains("asleep")), ("BYPASS", true), "{page}");
    assert_eq!(ask(&state, KIT, "/blog", &[]).await, said("MISS", "1 at kit.weft.test"));
    assert_eq!(ask(&state, KIT, "/blog", &check).await, said("HIT", "1 at kit.weft.test"));
}

/// What a check finds stale it is sent as it is, and has rendered again by nobody: that would wake the app.
#[tokio::test]
async fn an_uptime_check_has_no_stale_page_rendered_again() {
    let (dir, _, told) = project(&[("blog", expiring(60))]).await;
    let clock = Arc::new(weft_adapter_fakes::ManualClock::at(1_000));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    ask(&state, KIT, "/blog", &[]).await;
    clock.advance(std::time::Duration::from_secs(61));
    let check = [("user-agent", weft_domain::UPTIME_USER_AGENT)];
    for _ in 0..3 {
        assert_eq!(ask(&state, KIT, "/blog", &check).await, said("STALE", "1 at kit.weft.test"));
        tokio::task::yield_now().await;
    }
    // The turn to render it is free, so none is on its way.
    let folder = dir.path().join("page-cache/prj_1/rev_1");
    let kept = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap().path();
    assert!(state.pages.try_turn(&kept).is_some());
    assert_eq!(told.lock().unwrap().len(), 1);
}
