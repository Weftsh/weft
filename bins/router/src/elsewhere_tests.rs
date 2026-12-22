//! A rewrite to another site (decision 0154): asked in the visitor's name, told nothing Weft says to an app alone, and
//! only where it stands at a public address, whoever named it. `shop.weft.test`'s build rewrites `/api/:path*` to
//! `$API_ORIGIN/v1/:path*?key=ours`; the site is one of this machine's own ports, which only a test's client trusts.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::any;
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fetch::Origins;
use weft_domain::{
    BuildOutput, Conditions, ConfigKind, DeploySpec, OutputRoute, Rewrite, RouteEntry, Service, ServiceKind,
};
use weft_testkit::TempDir;

use crate::{RouterState, router};

const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const HOST: &str = "shop.weft.test";

/// What a site was asked.
#[derive(Debug, Clone)]
struct Asked {
    line: String,
    headers: HeaderMap,
    body: String,
}

impl Asked {
    fn says(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

/// A site that keeps what it is asked and answers with a cookie and a redirect of its own.
async fn site() -> (u16, Arc<Mutex<Vec<Asked>>>) {
    let listener = tokio::net::TcpListener::bind((LOCAL, weft_testkit::free_port())).await.unwrap();
    let (port, asked) = (listener.local_addr().unwrap().port(), Arc::new(Mutex::new(Vec::new())));
    let keeps = Arc::clone(&asked);
    let app = axum::Router::new().fallback(any(move |request: Request| async move {
        let (parts, body) = request.into_parts();
        let body = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
        let line = format!("{} {}", parts.method, parts.uri);
        keeps.lock().unwrap().push(Asked { line, headers: parts.headers, body });
        let answer = Response::builder().status(StatusCode::SEE_OTHER);
        let answer = answer.header("location", "/v1/done").header("set-cookie", "theirs=1");
        answer.body(Body::from("from the site")).unwrap()
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (port, asked)
}

/// A server whose shop, with an app of its own when `app`, rewrites to `$API_ORIGIN`, which the project sets to
/// `origin`.
fn shop(origin: &str, app: bool) -> TempDir {
    let dir = TempDir::new("router-elsewhere");
    let write = |name: &str, text: String| std::fs::write(dir.path().join(name), text).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    write("builds/prj_1/rev_1/index.html", "<h1>Home</h1>".to_owned());
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    if app {
        let (name, command) = ("web".to_owned(), "node server.js".to_owned());
        spec.services.push(Service { name, command, kind: ServiceKind::Web });
    }
    let to = |source: &str, destination: &str| Rewrite {
        env: vec!["API_ORIGIN".to_owned()],
        source: source.to_owned(),
        destination: destination.to_owned(),
        when: Conditions::default(),
    };
    spec.rewrites = vec![
        to("/api/:path*", "$API_ORIGIN/v1/:path*?key=ours&page=1#top"),
        to("/round", "$API_ORIGIN/round"),
        to("/named", "http://localhost:7/"),
        to("/metadata", "http://169.254.169.254/latest"),
        to("/beside", "http://10.0.0.1/"),
    ];
    write("builds/prj_1/rev_1.deploy.json", serde_json::to_string(&spec).unwrap());
    write("builds/prj_1/rev_1.route-env.json", serde_json::json!({"API_ORIGIN": origin}).to_string());
    let route = serde_json::json!(
        {"host": HOST, "project": "prj_1", "revision": "rev_1", "environment": "production"}
    );
    write("routes.json", serde_json::json!({ "routes": [route] }).to_string());
    dir
}

/// A router over `dir` whose client takes this machine for a public address, and `served_on` for its own doors.
fn trusting(dir: &TempDir, served_on: Vec<u16>) -> RouterState {
    RouterState::new(dir.path()).with_origins(Origins::trusting(vec![LOCAL], served_on).unwrap())
}

fn asking(method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Request {
    let mut request = Request::builder().method(method).uri(path).header("host", HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::from(body.to_owned())).unwrap();
    request.extensions_mut().insert(ConnectInfo(std::net::SocketAddr::from(([198, 51, 100, 7], 5_000))));
    request
}

async fn answered(state: &Arc<RouterState>, request: Request) -> (StatusCode, HeaderMap, String) {
    let (parts, body) = router(Arc::clone(state)).oneshot(request).await.unwrap().into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (parts.status, parts.headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_rewrite_reaches_the_site_a_variable_names_in_the_visitors_name() {
    let (port, asked) = site().await;
    // Of a build that is files alone, which answers nothing but GET and HEAD itself.
    let dir = shop(&format!("http://127.0.0.1:{port}"), false);
    let state = Arc::new(trusting(&dir, vec![port]));
    let sent = [("authorization", "Bearer theirs"), ("cookie", "cart=7"), ("x-weft-identity", "forged")];
    let request = asking("POST", "/api/orders/7?page=2", &sent, "two of them");
    let (status, headers, body) = answered(&state, request).await;
    // The site's answer is the visitor's, whole: its redirect is not followed here.
    assert_eq!((status, body.as_str()), (StatusCode::SEE_OTHER, "from the site"));
    assert_eq!(
        (&headers["location"], &headers["set-cookie"]),
        (&"/v1/done".parse().unwrap(), &"theirs=1".parse().unwrap())
    );
    let asked = asked.lock().unwrap().first().cloned().unwrap();
    assert_eq!(asked.line, "POST /v1/orders/7?key=ours&page=2", "the visitor's own parameter wins");
    assert_eq!(asked.body, "two of them");
    let own = format!("127.0.0.1:{port}");
    for (name, value) in [
        ("host", Some(own.as_str())),
        ("authorization", Some("Bearer theirs")),
        ("cookie", Some("cart=7")),
        ("x-forwarded-host", Some(HOST)),
        ("x-forwarded-for", Some("198.51.100.7")),
        ("x-weft-identity", None),
        ("cdn-loop", Some("weft")),
    ] {
        assert_eq!(asked.says(name), value, "{name}");
    }
    // The rest of that build is as it was.
    let (status, _, body) = answered(&state, asking("PUT", "/about", &[], "")).await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::METHOD_NOT_ALLOWED, "static deployments answer GET and HEAD only\n")
    );
}

/// The same from a build output, whose route names the site in its `dest`, and whose static files are all it has.
#[tokio::test]
async fn a_build_outputs_route_to_another_site_reaches_it_as_a_rewrite_does() {
    let (port, asked) = site().await;
    let dir = shop(&format!("http://127.0.0.1:{port}"), false);
    let to = |src: &str, dest: &str| {
        let (src, dest, env) = (src.to_owned(), Some(dest.to_owned()), vec!["API_ORIGIN".to_owned()]);
        let headers = vec![("x-from".to_owned(), "the route".to_owned())];
        OutputRoute::Route(RouteEntry { src, dest, env, headers, ..RouteEntry::default() })
    };
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.build.output_directory = Some(".vercel/output/static".into());
    let routes = vec![to("^/api/(.*)$", "$API_ORIGIN/v1/$1?key=ours")];
    spec.output = Some(BuildOutput { routes, ..BuildOutput::default() });
    let deploy = dir.path().join("builds/prj_1/rev_1.deploy.json");
    std::fs::write(deploy, serde_json::to_string(&spec).unwrap()).unwrap();
    let state = Arc::new(trusting(&dir, vec![port]));
    let (status, headers, body) = answered(&state, asking("POST", "/api/orders?page=2", &[], "one")).await;
    assert_eq!((status, body.as_str()), (StatusCode::SEE_OTHER, "from the site"));
    assert_eq!(headers["x-from"], "the route");
    let asked = asked.lock().unwrap().first().cloned().unwrap();
    assert_eq!((asked.line.as_str(), asked.body.as_str()), ("POST /v1/orders?key=ours&page=2", "one"));
    let (status, ..) = answered(&state, asking("POST", "/about", &[], "")).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

/// Whoever names the address, the deploy or a variable of the project's: what only this server can reach is not asked,
/// and the visitor is told why, without the address.
#[tokio::test]
async fn no_variable_leads_the_router_to_a_private_address_or_this_servers_own_ports() {
    let (port, asked) = site().await;
    let private = "This page comes from another site, whose address is private or this server's own: only a site at a \
                   public address is asked.\n";
    let own = format!("http://127.0.0.1:{port}");
    let dir = shop(&own, true);
    let state = RouterState::new(dir.path()).with_origins(Origins::new(vec![port]).unwrap());
    let state = Arc::new(state);
    for path in ["/api/x", "/named", "/metadata", "/beside"] {
        let (status, _, body) = answered(&state, asking("GET", path, &[], "")).await;
        assert_eq!((status, body.as_str()), (StatusCode::BAD_GATEWAY, private), "{path}");
    }
    // This server's own address is a public one, as a rule, and still asked at the router's own doors alone.
    let (status, _, body) =
        answered(&Arc::new(trusting(&dir, vec![80])), asking("GET", "/api/x", &[], "")).await;
    assert_eq!((status, body.as_str()), (StatusCode::BAD_GATEWAY, private));
    assert!(asked.lock().unwrap().is_empty(), "nothing was asked: {asked:?}");
}

#[tokio::test]
async fn a_site_that_is_not_there_is_told_apart_from_one_that_is_slow() {
    let shut = weft_testkit::free_port();
    let dir = shop(&format!("http://127.0.0.1:{shut}"), true);
    let (status, _, body) =
        answered(&Arc::new(trusting(&dir, vec![shut])), asking("GET", "/api/x", &[], "")).await;
    let refused = "This page comes from another site, which did not answer: it refused the connection.\n";
    assert_eq!((status, body.as_str()), (StatusCode::BAD_GATEWAY, refused));
    // Takes connections and says nothing.
    let quiet = tokio::net::TcpListener::bind((LOCAL, weft_testkit::free_port())).await.unwrap();
    let port = quiet.local_addr().unwrap().port();
    let origins =
        Origins::trusting(vec![LOCAL], vec![port]).unwrap().answering_within(Duration::from_millis(50));
    let dir = shop(&format!("http://127.0.0.1:{port}"), true);
    let state = Arc::new(RouterState::new(dir.path()).with_origins(origins));
    let (status, _, body) = answered(&state, asking("GET", "/api/x", &[], "")).await;
    let slow = "This page comes from another site, which took too long to answer.\n";
    assert_eq!((status, body.as_str()), (StatusCode::GATEWAY_TIMEOUT, slow));
}

/// Two sites on Weft that lead to each other, or one that leads to itself, would ask each other for good.
#[tokio::test]
async fn a_site_that_leads_back_here_is_asked_a_few_times_and_no_more() {
    let listener = tokio::net::TcpListener::bind((LOCAL, weft_testkit::free_port())).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = shop(&format!("http://127.0.0.1:{port}"), false);
    let (state, passes) = (Arc::new(trusting(&dir, vec![port])), Arc::new(AtomicUsize::new(0)));
    let (itself, count) = (router(Arc::clone(&state)), Arc::clone(&passes));
    // As this router's own door: the visitor's host again, as if the variable had named it.
    let door = axum::Router::new().fallback(any(move |mut request: Request| {
        count.fetch_add(1, Ordering::SeqCst);
        request.headers_mut().insert("host", HOST.parse().unwrap());
        *request.uri_mut() = "/round".parse().unwrap();
        itself.clone().oneshot(request)
    }));
    tokio::spawn(async move { axum::serve(listener, door).await.unwrap() });
    let (status, _, body) = answered(&state, asking("GET", "/round", &[], "")).await;
    let said = "This page leads to another site that leads back here, over and over.\n";
    assert_eq!((status, body.as_str()), (StatusCode::LOOP_DETECTED, said));
    assert_eq!(passes.load(Ordering::SeqCst), 5);
}
