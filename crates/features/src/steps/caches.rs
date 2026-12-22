//! `caches.feature`: what an app keeps in its image and page caches reaches the team's bucket (in memory here), and
//! a server that takes the app's build from it puts them back before the app starts (decision 0106).

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_ports::ObjectStore;

use crate::world::Weft;

/// An app that renders its one page again on every request, as Next.js renders a page whose time is up: it reads how
/// often it has, from the page it last rendered in its `.next`, and writes the page again.
fn renders_again(link: Option<&str>) -> Vec<(String, String)> {
    let link = link
        .map_or_else(String::new, |to| format!("os.symlink({to:?}, os.path.join(PAGES, \"leak.html\"))\n"));
    let server = format!(
        r#"import http.server, os

PAGES = os.path.join(".next", "server", "app")
PAGE = os.path.join(PAGES, "index.html")
os.makedirs(PAGES, exist_ok=True)
{link}
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        times = int(open(PAGE).read()) if os.path.isfile(PAGE) else 0
        times += 1
        with open(PAGE, "w") as page:
            page.write(str(times))
        body = ("rendered %d times" % times).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#
    );
    vec![("Procfile".to_owned(), "web: python3 server.py\n".to_owned()), ("server.py".to_owned(), server)]
}

#[given(regex = r"^the repository (\S+) is an app that renders its page again on every request$")]
fn an_app_that_renders_again(world: &mut Weft, repo: String) {
    world.repository = Some((repo, renders_again(None)));
}

#[given(
    regex = r#"^the repository (\S+) is an app that renders its page again on every request, beside a link to "(.+)"$"#
)]
fn an_app_that_links_out(world: &mut Weft, repo: String, to: String) {
    world.repository = Some((repo, renders_again(Some(&to))));
}

/// The server's clock moves on a minute, as its caches are sent once a minute, and its agent takes a turn.
#[when("a minute later the server takes its next turn")]
async fn a_minute_later(world: &mut Weft) {
    world.server_clock.as_ref().expect("no server is connected").advance(Duration::from_secs(60));
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
}

/// The project's id, by its name.
async fn id(world: &Weft, project: &str) -> String {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    state.projects().get(&weft_domain::TeamId::first(), project).await.unwrap().id.to_string()
}

/// The files each of the project's revisions' manifests lists in `area`, as the bucket holds them now.
async fn listed(world: &Weft, area: &str, id: &str) -> Vec<String> {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    let keys = bucket.list(&format!("{area}/{id}/")).await.unwrap_or_default();
    let mut files = Vec::new();
    for key in keys.iter().filter(|key| key.as_str().ends_with("/manifest.json")) {
        let bytes = bucket.get(key).await.ok().flatten().unwrap_or_default();
        // The manifest, then its seal.
        let mut said = serde_json::Deserializer::from_slice(&bytes).into_iter::<serde_json::Value>();
        let manifest = said.next().and_then(Result::ok).unwrap_or_default();
        files.extend(manifest["files"].as_object().into_iter().flat_map(|files| files.keys().cloned()));
    }
    files
}

/// The agent sends caches on a thread of its own: wait, a while at most, for what `holds` looks for to be listed.
async fn comes_to_list(
    world: &Weft,
    area: &str,
    project: &str,
    holds: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let id = id(world, project).await;
    let mut files = Vec::new();
    for _ in 0..500 {
        files = listed(world, area, &id).await;
        if holds(&files) {
            return files;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the bucket's {area}/{id}/ never came to list what was looked for: {files:?}");
}

#[then(regex = r#"^the bucket "(.+)" comes to hold (\d+) files? of (\S+)'s image cache$"#)]
async fn holds_images(world: &mut Weft, _name: String, count: usize, project: String) {
    comes_to_list(world, "image-cache", &project, |files| files.len() == count).await;
}

#[then(regex = r#"^the bucket "(.+)" comes to hold (\S+)'s rendered page "(.+)"$"#)]
async fn holds_the_page(world: &mut Weft, _name: String, project: String, page: String) {
    let name = format!("app/{page}");
    comes_to_list(world, "isr", &project, |files| files.contains(&name)).await;
}

#[then(regex = r#"^the bucket "(.+)" holds no rendered page "(.+)" of (\S+)'s$"#)]
async fn holds_no_page(world: &mut Weft, _name: String, page: String, project: String) {
    let id = id(world, &project).await;
    let name = format!("app/{page}");
    assert!(!listed(world, "isr", &id).await.contains(&name), "{name} is listed");
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    let keys = bucket.list(&format!("isr/{id}/")).await.unwrap();
    assert!(!keys.iter().any(|key| key.as_str().ends_with(&format!("/{name}"))), "{keys:?}");
}

#[then(regex = r"^the server holds (\d+) optimised images? of (\S+)'s, from the bucket$")]
async fn the_server_holds_images(world: &mut Weft, count: usize, project: String) {
    let id = id(world, &project).await;
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let revisions =
        std::fs::read_dir(data.join("image-cache").join(&id)).expect("no image cache for the project");
    let files: usize =
        revisions.flatten().map(|revision| std::fs::read_dir(revision.path()).unwrap().count()).sum();
    assert_eq!(files, count);
}
