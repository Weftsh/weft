//! `folder-deploys.feature`: `weft deploy --folder` from a folder of the scenario's own, run by the real CLI against
//! the real control plane and built by the real agent (decision 0096). The app answers `/` with its message.txt and
//! `/ls` with the names in its folder, so a scenario sees what was packed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use weft_domain::TeamId;
use weft_ports::{DeploymentStore, ObjectStore, ServerStore, UploadStore};
use weft_testkit::TempDir;

use crate::steps::pool::WITHIN;
use crate::steps::projects::weft;
use crate::world::{TOKEN, Weft};

/// An HTTP server on `$PORT` that answers `/ls` with the names in its folder, in order, and anything else with its
/// message.txt.
const SERVER: &str = r#"import http.server, os

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/ls":
            body = " ".join(sorted(os.listdir("."))).encode()
        else:
            body = open("message.txt", "rb").read()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#;

fn folder(world: &mut Weft) -> PathBuf {
    world.folder.get_or_insert_with(|| TempDir::new("features-folder")).path().to_owned()
}

fn write(world: &mut Weft, path: &str, text: &str) {
    let path = folder(world).join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn git(folder: &Path, args: &[&str]) {
    let ran = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["-c", "user.name=weft", "-c", "user.email=weft@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

#[given(regex = r#"^a folder holding an app whose message.txt says "([^"]*)"$"#)]
fn a_folder(world: &mut Weft, message: String) {
    write(world, "Procfile", "web: python3 server.py\n");
    write(world, "server.py", SERVER);
    write(world, "message.txt", &message);
}

#[given(
    regex = r#"^a git checkout holding an app whose message.txt says "([^"]*)", which ignores "([^"]+)"$"#
)]
fn a_checkout(world: &mut Weft, message: String, ignored: String) {
    a_folder(world, message);
    write(world, ".gitignore", &format!("{ignored}\n"));
    let folder = folder(world);
    git(&folder, &["init", "-q"]);
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-q", "-m", "first"]);
}

#[given(regex = r#"^its message.txt now says "([^"]*)"$"#)]
fn now_says(world: &mut Weft, message: String) {
    write(world, "message.txt", &message);
}

#[given(regex = r#"^it holds "([^"]+)"$"#)]
fn it_holds(world: &mut Weft, path: String) {
    write(world, &path, "stays on this machine");
}

/// The scenario's folder is where every `weft` command runs (`weft_piped`): this says so in the scenario's words.
#[when(regex = r"^I run `(.+)` in the folder$")]
async fn i_run_in_the_folder(world: &mut Weft, command: String) {
    folder(world);
    let outcome = weft(world, &command, TOKEN).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

/// What deploys the scenario's folder, as every `weft` command runs in it.
const FROM_THE_FOLDER: &str = "weft deploy shop --folder .";

#[given(regex = r"^(srv_\d+) with (\d+) MB runs shop's production, deployed from the folder$")]
async fn runs_the_folder(world: &mut Weft, id: String, memory_mb: u64) {
    super::pool::join(world, &id, memory_mb).await;
    super::moves::deploy_shop_by(world, FROM_THE_FOLDER, &id).await;
}

#[given(regex = r"^docs, deployed from the folder, is live on (srv_\d+) too$")]
async fn docs_is_live(world: &mut Weft, id: String) {
    for command in ["weft projects create docs --repo acme/docs", "weft deploy docs --folder ."] {
        let outcome = weft(world, command, TOKEN).await;
        assert_eq!(outcome.code, 0, "{outcome:?}");
    }
    let state = world.control_plane.clone().expect("the control plane is not running");
    let docs = state.projects().get(&TeamId::first(), "docs").await.unwrap().id;
    let deadline = Instant::now() + WITHIN;
    while state.deployments.alias(&docs).await.unwrap().current().is_none() {
        assert!(Instant::now() < deadline, "docs is not live");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let placements = state.servers.placements().await.unwrap();
    assert!(placements.iter().any(|p| p.project == docs && p.server.as_str() == id), "{placements:?}");
}

#[given(
    regex = r"^(srv_\d+) with (\d+) MB and (\d+) processors runs shop's production, deployed from the folder, taking spreads$"
)]
async fn runs_the_folder_taking_spreads(world: &mut Weft, id: String, memory_mb: u64, cpus: u32) {
    super::spreads::joins(world, &id, memory_mb, cpus).await;
    super::moves::deploy_shop_by(world, FROM_THE_FOLDER, &id).await;
}

/// The uploads whose archive the control plane holds itself.
async fn held(world: &Weft) -> usize {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let team = TeamId::first();
    let mut held = 0;
    for upload in state.uploads.list(&team).await.unwrap() {
        if state.uploads().archive(&team, &upload.id).await.unwrap().is_some() {
            held += 1;
        }
    }
    held
}

#[then("the control plane holds one upload")]
async fn holds_one(world: &mut Weft) {
    assert_eq!(held(world).await, 1);
}

#[then("the control plane holds no uploads")]
async fn holds_none(world: &mut Weft) {
    assert_eq!(held(world).await, 0);
}

#[then(regex = r#"^the bucket "(.+)" holds (\S+)'s upload$"#)]
async fn the_bucket_holds_the_upload(world: &mut Weft, _name: String, project: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = state.projects().get(&TeamId::first(), &project).await.unwrap().id;
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    let kept = bucket.list(&format!("uploads/{id}/")).await.unwrap();
    assert_eq!(kept.len(), 1, "{kept:?}");
}

#[then(regex = r#"^the bucket "(.+)" holds no uploads$"#)]
async fn the_bucket_holds_none(world: &mut Weft, _name: String) {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    let kept = bucket.list("uploads/").await.unwrap();
    assert!(kept.is_empty(), "{kept:?}");
}

#[then(regex = r"^`weft deployments list (\S+)` shows a ready deployment of (\S+)$")]
async fn shows_a_ready_deployment(world: &mut Weft, project: String, branch: String) {
    let outcome = weft(world, &format!("weft --json deployments list {project}"), TOKEN).await;
    let listed: Vec<serde_json::Value> = serde_json::from_str(&outcome.stdout).unwrap();
    let found = listed.iter().any(|d| d["branch"] == branch.as_str() && d["status"] == "ready");
    assert!(found, "{}", outcome.stdout);
}
