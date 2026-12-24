//! `disk-floor.feature`: a server keeps a floor of free disk (decision 0185). The scenario's server reads its disk
//! from a stand-in: as roomy as the real one until a step says it is nearly full, then a disk just big enough that 5% of
//! it is free, measured afresh at each look from what its data folder holds, so what a removal frees or an app writes
//! moves it.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use cucumber::{given, then, when};
use weft_domain::{FreeDisk, TeamId};

use super::https::ANSWERED_WITHIN;
use crate::world::Weft;

/// How big the scenario's disk is, once a step makes it nearly full; none while it has room.
#[derive(Debug, Clone, Default)]
pub(crate) struct Disk(Arc<Mutex<Option<u64>>>);

impl Disk {
    /// What the server's agent reads its disk with.
    pub(crate) fn gauge(&self) -> impl Fn(&Path) -> Option<FreeDisk> + Send + Sync + 'static {
        let size = Arc::clone(&self.0);
        move |data: &Path| {
            let total = (*size.lock().unwrap_or_else(PoisonError::into_inner))?;
            let free = total.saturating_sub(used(data));
            Some(FreeDisk {
                bytes_free: free,
                bytes_total: total,
                files_free: 1_000_000,
                files_total: 1_000_000,
            })
        }
    }

    fn set(&self, size: Option<u64>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = size;
    }
}

/// The bytes the files under `folder` hold, following no link.
fn used(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => used(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |file| file.len()),
            _ => 0,
        })
        .sum()
}

fn data(world: &Weft) -> &Path {
    world.agent_data.as_ref().expect("no server is connected").path()
}

/// An app that answers "hello" and, for each visit, writes 64 KB to a file of its own in its folder.
#[given(regex = r"^the repository (\S+) is an app that writes a file on each visit$")]
fn an_app_that_writes_on_each_visit(world: &mut Weft, repo: String) {
    let mut files = crate::steps::apps::app_files("hello");
    let writes = "import os, uuid\n_answer = http.server.BaseHTTPRequestHandler.send_response\n\
                  def _write_then_answer(self, *args, **kwargs):\n    \
                  os.makedirs(\"visits\", exist_ok=True)\n    \
                  open(os.path.join(\"visits\", uuid.uuid4().hex), \"wb\").write(b\"x\" * 65536)\n    \
                  return _answer(self, *args, **kwargs)\n\
                  http.server.BaseHTTPRequestHandler.send_response = _write_then_answer\n";
    if let Some((_, server)) = files.iter_mut().find(|(name, _)| name == "server.py") {
        let first_line = server.find('\n').map_or(0, |end| end + 1);
        server.insert_str(first_line, writes);
    }
    world.repository = Some((repo, files));
}

#[given("the server's disk is nearly full")]
#[when("the server's disk is nearly full")]
fn the_disk_is_nearly_full(world: &mut Weft) {
    let used = used(data(world));
    world.disk.set(Some(used.saturating_mul(100) / 95));
}

#[given("the server's disk has room again")]
#[when("the server's disk has room again")]
fn the_disk_has_room(world: &mut Weft) {
    world.disk.set(None);
}

#[given("the server looked at its disk")]
#[when("the server looks at its disk")]
async fn the_server_looks_at_its_disk(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.look_at_disk()).await.unwrap();
}

#[given(regex = r"^(\S+) was visited$")]
#[when(regex = r"^(\S+) is visited$")]
async fn it_is_visited(world: &mut Weft, host: String) {
    let (status, said) = crate::steps::builds::through_the_router(world, &format!("{host}/")).await;
    assert_eq!(status, 200, "{said}");
}

/// The revisions of `project` built here, newest first.
async fn revisions(world: &Weft, project: &str) -> (String, Vec<String>) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), project).await.unwrap();
    let listed = state.deployments().list(&project.id).await.unwrap().revisions;
    (project.id.as_str().to_owned(), listed.iter().map(|revision| revision.id.as_str().to_owned()).collect())
}

#[then(regex = r"^the files (\S+) wrote are still on the server$")]
async fn the_files_are_kept(world: &mut Weft, project: String) {
    let (id, revisions) = revisions(world, &project).await;
    let newest = revisions.first().expect("no revision");
    let visits = data(world).join("builds").join(id).join(newest).join("visits");
    let written = std::fs::read_dir(&visits).map(Iterator::count).unwrap_or(0);
    assert!(written > 0, "nothing is left in {}", visits.display());
}

/// Turns until the server runs nothing of `project`'s first revision: an old revision is let go of by the router
/// before it stops, which takes more than one turn.
#[given(regex = r"^the server has stopped (\S+)'s first revision$")]
async fn the_first_revision_stopped(world: &mut Weft, project: String) {
    let (id, revisions) = revisions(world, &project).await;
    let first = revisions.last().expect("no revision");
    let prefix = format!("{id}.{first}.");
    let deadline = Instant::now() + ANSWERED_WITHIN;
    loop {
        crate::steps::replicas::take_a_turn(world).await;
        let runs = std::fs::read_dir(data(world).join("run")).into_iter().flatten().flatten().any(|entry| {
            entry.file_name().to_str().is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".pid"))
        });
        if !runs {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the server still runs {first} after {ANSWERED_WITHIN:?} of turns"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[given(regex = r"^(\S+)'s first build was made two hours ago and holds a megabyte$")]
async fn the_first_build_is_old_and_big(world: &mut Weft, project: String) {
    let (id, revisions) = revisions(world, &project).await;
    let first = revisions.last().expect("no revision");
    let builds = data(world).join("builds").join(id);
    std::fs::write(builds.join(first).join("big"), vec![0_u8; 1 << 20]).unwrap();
    let kept =
        std::fs::File::options().write(true).open(builds.join(format!("{first}.deploy.json"))).unwrap();
    kept.set_modified(SystemTime::now() - Duration::from_secs(2 * 60 * 60)).unwrap();
}

#[then(regex = r"^(\S+)'s first build is gone from the server$")]
async fn the_first_build_is_gone(world: &mut Weft, project: String) {
    let (id, revisions) = revisions(world, &project).await;
    let first = revisions.last().expect("no revision");
    let builds = data(world).join("builds").join(id);
    // What the agent runs, and what it stopped, say why a build it could not remove stayed.
    let running = std::fs::read_to_string(data(world).join("upstreams.json")).unwrap_or_default();
    assert!(
        !builds.join(format!("{first}.deploy.json")).exists(),
        "{first} is still kept; running: {running}"
    );
    assert!(!builds.join(first).exists(), "{first}'s folder is still there; running: {running}");
}
