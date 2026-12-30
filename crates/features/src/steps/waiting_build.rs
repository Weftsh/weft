//! A build that waits for its scenario, so that a step can look at everything else while the server is building; and an
//! app that waits for it before it listens, for as long as its deploy is not done. The
//! build waits for the step, never the step for the build: one that ended by itself was over in a fifth of a second, and
//! a step that looked for it from a busy thread never saw it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use tokio::task::JoinHandle;
use weft_agent::Done;

use super::https::ANSWERED_WITHIN;
use super::time_that_ran::Limit;
use crate::world::Weft;

/// The files such a build writes as it begins, and waits for.
fn marks(world: &Weft) -> (PathBuf, PathBuf) {
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    (data.join("build-began"), data.join("build-may-end"))
}

/// A command that waits until `ends` and then does `last`. It ends by itself once the scenario's folder is gone, so that
/// one whose step failed leaves nothing behind.
fn waits(world: &Weft, last: &str) -> String {
    let (began, may_end) = marks(world);
    for old in [&began, &may_end] {
        let _ = std::fs::remove_file(old);
    }
    let (began, may_end) = (began.display(), may_end.display());
    format!("touch '{began}'; while [ -e '{began}' ] && [ ! -e '{may_end}' ]; do sleep 0.02; done; {last}")
}

/// Gives the repository an app that answers `greeting`, whose build waits until `ends` and then does `last`.
pub(super) fn commit(world: &Weft, greeting: &str, last: &str) {
    let build = waits(world, last);
    let platform =
        serde_json::json!({ "buildCommand": build, "processes": { "web": "python3 server.py" } }).to_string();
    let server = super::apps::app_answering(greeting);
    let files = [("platform.json", platform.as_str()), ("server.py", server.as_str())];
    world.source.as_ref().expect("no server is connected").commit(&files);
}

/// The server's turn, once the build it was given waits.
pub(super) async fn begins(world: &Weft) -> JoinHandle<Option<Done>> {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let (began, _) = marks(world);
    let building = tokio::task::spawn_blocking(move || agent.run_once().unwrap());
    let limit = Limit::of(ANSWERED_WITHIN);
    while !began.exists() {
        assert!(!building.is_finished(), "the server's turn ended, and no build waited for this step");
        assert!(!limit.is_over(), "the server began no build");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    building
}

/// Lets the build go on, and says what the server's turn did.
pub(super) async fn ends(world: &Weft, building: JoinHandle<Option<Done>>) -> Option<Done> {
    assert!(!building.is_finished(), "the build ended before the scenario let it");
    std::fs::write(marks(world).1, "").unwrap();
    building.await.unwrap()
}

#[given(regex = r#"^the repository \S+ changes to answer "([^"]+)", in a build that waits$"#)]
fn changes_in_a_build_that_waits(world: &mut Weft, greeting: String) {
    commit(world, &greeting, "true");
}

#[given(regex = r#"^the repository \S+ changes to a build that waits, says "([^"]+)" and fails$"#)]
fn changes_to_a_build_that_waits_and_fails(world: &mut Weft, said: String) {
    commit(world, "never live", &format!("echo '{said}' >&2; exit 1"));
}

#[given(regex = r#"^the repository \S+ changes to answer "([^"]+)", once it is let listen$"#)]
#[when(regex = r#"^the repository \S+ changes to answer "([^"]+)", once it is let listen$"#)]
fn changes_to_an_app_that_waits(world: &mut Weft, greeting: String) {
    let procfile = format!("web: {}\n", waits(world, "exec python3 server.py"));
    let server = super::apps::app_answering(&greeting);
    let files = [("Procfile", procfile.as_str()), ("server.py", server.as_str())];
    world.source.as_ref().expect("no server is connected").commit(&files);
}

#[when("the server waits for that app to listen")]
#[when("the server begins to build")]
async fn the_server_begins_to_build(world: &mut Weft) {
    world.building = Some(begins(world).await);
}

#[then("that app is still waited for, and listens once it is let")]
#[when("that build ends")]
async fn that_build_ends(world: &mut Weft) {
    let building = world.building.take().expect("no build waits");
    world.done = Some(ends(world, building).await);
}
