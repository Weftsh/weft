//! `blobs.feature`: a project's files in its team's bucket (decision 0058). The bucket is in memory and served over
//! HTTP on a port of the scenario's own, so the real CLI and the app move bytes to and from it by the URLs the real
//! control plane signs, judged at the control plane's clock.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, Uri};
use cucumber::{given, then, when};
use weft_adapter_fakes::{ManualClock, MemoryStore};
use weft_ports::{Clock, ObjectStore};
use weft_testkit::TempDir;

use super::builds::answer;
use crate::world::Weft;

/// Serves `store` over HTTP, as S3 serves a bucket: each request is answered by the store at `clock`'s time, and
/// the store signs its URLs there from now on.
pub(super) async fn serve(store: &Arc<MemoryStore>, clock: Arc<ManualClock>) {
    async fn answered(
        State((store, clock)): State<(Arc<MemoryStore>, Arc<ManualClock>)>,
        method: Method,
        uri: Uri,
        body: Bytes,
    ) -> (axum::http::StatusCode, Vec<u8>) {
        let asked = uri.path_and_query().map_or("/", |path| path.as_str());
        let (status, bytes) = store.answer(method.as_str(), asked, body.to_vec(), clock.now());
        (axum::http::StatusCode::from_u16(status).unwrap(), bytes)
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    store.serve_at(&format!("http://{}", listener.local_addr().unwrap()));
    let app = axum::Router::new().fallback(answered).with_state((Arc::clone(store), clock));
    tokio::spawn(async move { axum::serve(listener, app).await });
}

/// The folder the scenario's commands run in (their `PWD`), made the first time a step needs it.
fn folder(world: &mut Weft) -> PathBuf {
    world.folder.get_or_insert_with(|| TempDir::new("features-folder")).path().to_owned()
}

#[given(regex = r#"^a file "([^"]+)" holding "([^"]*)"$"#)]
fn a_file(world: &mut Weft, name: String, text: String) {
    std::fs::write(folder(world).join(name), text).unwrap();
}

/// Sparse: it has the size and takes no room.
#[given(regex = r#"^a file "([^"]+)" of (\d+) bytes$"#)]
fn a_file_of(world: &mut Weft, name: String, bytes: u64) {
    std::fs::File::create(folder(world).join(name)).unwrap().set_len(bytes).unwrap();
}

#[then(regex = r#"^the file "([^"]+)" holds "([^"]*)"$"#)]
fn the_file_holds(world: &mut Weft, name: String, text: String) {
    let path = folder(world).join(&name);
    let held = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
    assert_eq!(held, text);
}

#[then(regex = r#"^the bucket "(.+)" holds "([^"]*)" in (\S+)'s blobs at "([^"]+)"$"#)]
async fn the_bucket_holds(world: &mut Weft, _name: String, text: String, project: String, path: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = state.projects().get(&weft_domain::TeamId::first(), &project).await.unwrap().id;
    let key = weft_domain::ObjectKey::parse(&format!("blobs/{id}/{path}")).unwrap();
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    assert_eq!(bucket.get(&key).await.unwrap(), Some(text.into_bytes()), "nothing at {key}");
}

/// A request to `url` with nothing but the URL: no token, as anyone handed it would send it.
async fn fetch(method: &'static str, url: String, body: &'static str) -> (u16, String) {
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let response = if method == "PUT" { agent.put(&url).send(body) } else { agent.get(&url).call() };
        let mut response = response.unwrap();
        (response.status().as_u16(), response.body_mut().read_to_string().unwrap_or_default())
    })
    .await
    .unwrap()
}

/// The URL the last command printed.
fn printed(world: &Weft) -> String {
    let url = world.last().stdout.trim().to_owned();
    assert!(url.starts_with("http://"), "the command printed no URL: {url}");
    url
}

#[then(regex = r#"^the URL it printed answers (\d+) with "([^"]*)"$"#)]
async fn the_url_answers(world: &mut Weft, status: u16, text: String) {
    assert_eq!(fetch("GET", printed(world), "").await, (status, text));
}

#[then("the URL it printed refuses a file sent to it")]
async fn refuses_a_file(world: &mut Weft) {
    let (status, said) = fetch("PUT", printed(world), "a picture of mallory").await;
    assert_eq!(status, 403, "{said}");
}

#[then(regex = r#"^the URL it printed, changed to "([^"]+)", is refused$"#)]
async fn changed_is_refused(world: &mut Weft, other: String) {
    let url = printed(world);
    let (path, query) = url.split_once('?').unwrap();
    let (project, _) = path.rsplit_once("/avatars/").expect("a URL for a file under avatars/");
    let (status, said) = fetch("GET", format!("{project}/{other}?{query}"), "").await;
    assert_eq!(status, 403, "{said}");
}

#[then("the URL it printed is refused")]
async fn is_refused(world: &mut Weft) {
    let (status, said) = fetch("GET", printed(world), "").await;
    assert_eq!(status, 403, "{said}");
}

#[when(regex = r#"^the app keeps "([^"]*)" at "([^"]+)"$"#)]
async fn the_app_keeps(world: &mut Weft, text: String, path: String) {
    let hex = |text: &str| text.bytes().map(|byte| format!("{byte:02x}")).collect::<String>();
    let url = format!("shop.weft.test/keep?path={}&body={}", hex(&path), hex(&text));
    let (status, _, said) = answer(world, &url, &[]).await;
    assert_eq!(status, 200, "the app could not keep it: {said}");
}
