//! A server waiting for work in a held claim (decision 0043): the real agent's own loop, on a thread of its
//! own, against the scenario's control plane.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cucumber::{given, then};
use weft_control_plane::changes::Changes;
use weft_domain::TeamId;

use super::builds::{connect, through_the_router};
use super::server_data::{ServerData, Writes};
use crate::world::Weft;

/// The agent's loop, stopped when the scenario ends; its held claim is answered then, so it does not wait out
/// the hold.
#[derive(Debug)]
pub(crate) struct Running {
    stop: Arc<AtomicBool>,
    changes: Changes,
    /// The loop's thread, which holds the agent: once it ends the agent is dropped, and with it the apps it runs.
    thread: Option<std::thread::JoinHandle<Result<(), weft_agent::LoopDied>>>,
    /// The agent's folder, and whether its server is still there: a loop slower to stop writes on into it.
    folder: PathBuf,
    writes: Writes,
}

impl Running {
    /// Whether the agent's loop was told to stop: by the scenario ending, or by the agent itself, to move release.
    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// Starts the connected server's own loop on a thread of its own, until the scenario ends or the agent stops itself.
pub(super) fn run(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let data = world.agent_data.as_ref().expect("no server is connected");
    let loop_ = running(world, agent, data);
    world.running = Some(loop_);
}

/// `agent`'s own loop on a thread of its own, as on a server, until what this returns is dropped; `data` is its folder.
pub(super) fn running(world: &Weft, agent: Arc<weft_agent::Agent>, data: &ServerData) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let running = Arc::clone(&stop);
    let thread = std::thread::spawn(move || agent.run_until(&running));
    let changes = world.control_plane.as_ref().expect("the control plane is not running").changes.clone();
    Running { stop, changes, thread: Some(thread), folder: data.path().to_owned(), writes: data.writes() }
}

impl Drop for Running {
    /// Stops the loop and waits, a while at most, for its thread to end: the agent it drops stops its apps, which
    /// would otherwise outlive the run when the last scenario ends with the process. The runtime has other threads
    /// to answer the claim the loop is in. A loop slower than that is waited for apart (`late`).
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.changes.close();
        let Some(thread) = self.thread.take() else { return };
        super::late::wait(thread, &self.folder, self.writes.clone(), Duration::from_secs(15));
    }
}

#[given("a server is connected and waiting for work")]
async fn a_server_waiting_for_work(world: &mut Weft) {
    // Told to wait a minute between claims answered at once, the server can only start a deploy in time if
    // its claim is held and answered as the deploy is asked for.
    world.server_poll = Some(Duration::from_secs(60));
    connect(world).await;
    run(world);
    let changes = world.control_plane.as_ref().expect("the control plane is not running").changes.clone();
    // The turn before its claim takes seconds on a busy machine (`turns.rs`).
    let deadline = Instant::now() + super::https::ANSWERED_WITHIN;
    while changes.held(&TeamId::first()) == 0 {
        assert!(Instant::now() < deadline, "the server's claim was never held");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[then(expr = "within {int} seconds the router serves {string} at {string}")]
async fn within_seconds_the_router_serves(
    world: &mut Weft,
    seconds: u64,
    body: String,
    host_and_path: String,
) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        let (status, text) = through_the_router(world, &host_and_path).await;
        if status == 200 && text.contains(&body) {
            return;
        }
        assert!(Instant::now() < deadline, "after {seconds} s the router answered {status}: {text}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
