//! A server waiting for work in a held claim (decision 0043): the real agent's own loop, on a thread of its
//! own, against the scenario's control plane, which notes how each claim was answered.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::Response;
use cucumber::{given, then};
use weft_contracts::{AppsReport, Claimed};
use weft_control_plane::changes::Changes;
use weft_domain::{ServerApps, TeamId, Timestamp};
use weft_ports::AppStateStore as _;

use super::builds::{connect, through_the_router};
use super::https::ANSWERED_WITHIN;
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
    /// Its claims for work, when the scenario connected it to a control plane that notes them.
    claims: Claims,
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
    let thread = std::thread::spawn(move || {
        let (beside, ran) = (agent.threads_beside(), agent.run_until(&running));
        drop(agent);
        // What its loops started writes into its folder too: a loop stopped late may have started it since.
        super::server_data::ended(beside.under_way());
        ran
    });
    let changes = world.control_plane.as_ref().expect("the control plane is not running").changes.clone();
    let (folder, writes) = (data.path().to_owned(), data.writes());
    Running { stop, changes, thread: Some(thread), folder, writes, claims: Claims::default() }
}

impl Drop for Running {
    /// Stops the loop and waits, a while at most, for its thread to end: the agent it drops stops its apps, which
    /// would otherwise outlive the run when the last scenario ends with the process. The runtime has other threads
    /// to answer the claim the loop is in. A loop slower than that is waited for apart (`late`).
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.claims.1.store(false, Ordering::SeqCst);
        self.changes.close();
        let Some(thread) = self.thread.take() else { return };
        super::late::wait(thread, &self.folder, self.writes.clone(), Duration::from_secs(15));
    }
}

/// How a claim for work was answered.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answered {
    /// With something to do.
    Given,
    /// The routing table moved: the agent reads it and claims again.
    Changed,
    /// With nothing, as when its hold ran out.
    Nothing,
    /// Not with a claim's answer.
    Failed(String),
}

/// What an agent says of its apps beside its claims.
const OF_ITS_APPS: [&str; 3] = ["/v1/agent/metrics", "/v1/agent/disk", weft_contracts::APPS_ROUTE.1];

/// The agent's claims for work: how many were asked, and how each was answered, in the order of the answers. And
/// whether what it says of its apps is left without an answer, and how many such calls were.
#[derive(Debug, Clone, Default)]
struct Claims(Arc<Mutex<(usize, Vec<Answered>)>>, Arc<AtomicBool>, Arc<AtomicUsize>);

impl Claims {
    fn noted(&self) -> MutexGuard<'_, (usize, Vec<Answered>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn one_waits(&self) -> bool {
        let noted = self.noted();
        noted.0 > noted.1.len()
    }
}

/// The layer that notes them, in front of the control plane the agent calls.
async fn note(State(claims): State<Claims>, request: Request, next: Next) -> Response {
    if OF_ITS_APPS.contains(&request.uri().path()) && claims.1.load(Ordering::SeqCst) {
        claims.2.fetch_add(1, Ordering::SeqCst);
        while claims.1.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    if request.uri().path() != "/v1/agent/claim" {
        return next.run(request).await;
    }
    claims.noted().0 += 1;
    let (parts, body) = next.run(request).await.into_parts();
    let bytes = to_bytes(body, usize::MAX).await.unwrap_or_default();
    let answered = match serde_json::from_slice::<Claimed>(&bytes) {
        Ok(claimed) if parts.status.is_success() => match claimed {
            Claimed { job: Some(_), .. } | Claimed { update: Some(_), .. } => Answered::Given,
            Claimed { changed: true, .. } => Answered::Changed,
            _ => Answered::Nothing,
        },
        _ => Answered::Failed(format!("{}: {}", parts.status, String::from_utf8_lossy(&bytes))),
    };
    claims.noted().1.push(answered);
    Response::from_parts(parts, Body::from(bytes))
}

/// What servers say of their apps, as the control plane takes it: by server, the calls it is still acting on, and whether
/// the last to end had no answer.
#[derive(Debug, Clone, Default)]
pub(super) struct Words(Arc<Mutex<BTreeMap<String, Calls>>>);

#[derive(Debug, Default)]
struct Calls {
    under_way: usize,
    unanswered: bool,
}

/// One such call, until dropped: it was answered, or whoever made it has gone.
#[derive(Debug)]
pub(super) struct Call {
    of: Words,
    server: String,
    answered: bool,
}

impl Words {
    fn calls(&self) -> MutexGuard<'_, BTreeMap<String, Calls>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `server` says something, from now until what this returns is dropped.
    pub(super) fn begins(&self, server: &str) -> Call {
        self.calls().entry(server.to_owned()).or_default().under_way += 1;
        Call { of: self.clone(), server: server.to_owned(), answered: false }
    }

    /// Whether the control plane has answered all that `server` said. One that said nothing here has no answer to come.
    fn answered(&self, server: &str) -> bool {
        self.calls().get(server).is_none_or(|calls| calls.under_way == 0 && !calls.unanswered)
    }
}

impl Call {
    pub(super) fn answer(mut self) {
        self.answered = true;
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut calls = self.of.calls();
        let its = calls.entry(self.server.clone()).or_default();
        its.under_way -= 1;
        its.unanswered = !self.answered;
    }
}

/// The layer that notes them, in front of a control plane. A report that does not read is refused, and nothing is stored.
pub(super) async fn note_words(State(words): State<Words>, request: Request, next: Next) -> Response {
    if request.uri().path() != weft_contracts::APPS_ROUTE.1 {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, usize::MAX).await.unwrap_or_default();
    let said = serde_json::from_slice::<AppsReport>(&bytes).ok();
    let call = said.map(|report| words.begins(&report.server));
    let response = next.run(Request::from_parts(parts, Body::from(bytes))).await;
    // One that failed is said again: until then the control plane is not done with it.
    if let Some(call) = call.filter(|_| response.status().is_success()) {
        call.answer();
    }
    response
}

/// What each server last said of its apps and its certificates, since `since`, but for a server the control plane has not
/// answered yet: it stores a word first and acts on it after, by the clock as it is then, so a step that went on once the
/// word was stored would move the clock under it (#2007). A step waits by looking again.
pub(super) async fn answered_words(world: &Weft, since: Timestamp) -> Vec<ServerApps> {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let mut words = state.app_states.read(&TeamId::first(), since).await.unwrap();
    // Only after the read: whatever it found was noted before it was stored.
    let noted = world.serving.as_ref().expect("the control plane is not running").words();
    words.retain(|word| noted.answered(word.server.as_str()));
    words
}

/// Whether the deploy was given to the claim that waited for it: `before` are the answers up to when the deploy had
/// been asked for, and `since` those after. None while no answer says so yet. A claim that was open then, or came
/// later, finds the deploy as it is woken or as it looks first; only one that nothing woke, and that waited out its
/// hold, is answered with nothing.
fn given_to_the_one_waiting(before: &[Answered], since: &[Answered]) -> Option<Result<(), String>> {
    if before.contains(&Answered::Given) {
        return Some(Ok(()));
    }
    match since.iter().find(|answered| **answered != Answered::Changed)? {
        Answered::Given => Some(Ok(())),
        Answered::Failed(why) => Some(Err(format!("the claim failed: {why}"))),
        _ => Some(Err(
            "the deploy did not wake it: the claim waited out its hold, answered with nothing".into()
        )),
    }
}

#[given("a server is connected and waiting for work")]
async fn a_server_waiting_for_work(world: &mut Weft) {
    // Told to wait a minute between claims answered at once, the server is not there to be given a deploy unless its
    // claim is held and answered as the deploy is asked for.
    world.server_poll = Some(Duration::from_secs(60));
    let state = world.control_plane.as_deref().expect("the control plane is not running").clone();
    let changes = state.changes.clone();
    // The same control plane at an address of the server's own, where its claims are noted.
    let claims = Claims::default();
    let noting = weft_control_plane::router(state)
        .layer(from_fn(crate::answers::held))
        .layer(from_fn_with_state(claims.clone(), note))
        .layer(from_fn_with_state(
            world.serving.as_ref().expect("it is serving").words().clone(),
            note_words,
        ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let noted_at = format!("http://{}", listener.local_addr().unwrap());
    let serving = tokio::spawn(async move { axum::serve(listener, noting).await });
    let api = world.api.replace(noted_at);
    connect(world).await;
    world.api = api;
    world.agent_data.as_mut().expect("no server is connected").hold(serving.abort_handle());
    run(world);
    world.running.as_mut().expect("no server is running").claims = claims.clone();
    // The turn before its claim takes seconds on a busy machine (`turns.rs`). Its claim for background jobs is held too.
    let deadline = Instant::now() + ANSWERED_WITHIN;
    while !claims.one_waits() || changes.held(&TeamId::first()) == 0 {
        assert!(Instant::now() < deadline, "the server's claim was never held: {:?}", claims.noted());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[given("the control plane answers nothing the server says of its apps")]
fn answers_nothing_of_its_apps(world: &mut Weft) {
    world.running.as_ref().expect("no server is running").claims.1.store(true, Ordering::SeqCst);
}

#[then("what the server says of its apps still waits for an answer")]
fn what_it_says_waits(world: &mut Weft) {
    let left = world.running.as_ref().expect("no server is running").claims.2.load(Ordering::SeqCst);
    assert!(left > 0, "it said nothing of its apps");
}

#[then("the server is given the deploy in the claim it was waiting in")]
async fn given_the_deploy_as_it_waited(world: &mut Weft) {
    let claims = &world.running.as_ref().expect("no server is running").claims;
    let asked_by = claims.noted().1.len();
    let deadline = Instant::now() + ANSWERED_WITHIN;
    loop {
        let last = Instant::now() >= deadline;
        let noted = claims.noted().clone();
        let (before, since) = noted.1.split_at(asked_by);
        if let Some(given) = given_to_the_one_waiting(before, since) {
            given.unwrap_or_else(|why| panic!("{why}; {} claims, answered {:?}", noted.0, noted.1));
            return;
        }
        assert!(!last, "the server was never given the deploy: {} claims, answered {:?}", noted.0, noted.1);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[then(expr = "the router comes to serve {string} at {string}")]
async fn the_router_comes_to_serve(world: &mut Weft, body: String, host_and_path: String) {
    let deadline = Instant::now() + ANSWERED_WITHIN;
    loop {
        let last = Instant::now() >= deadline;
        let (status, text) = through_the_router(world, &host_and_path).await;
        if status == 200 && text.contains(&body) {
            return;
        }
        assert!(!last, "after {ANSWERED_WITHIN:?} the router still answered {status}: {text}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
