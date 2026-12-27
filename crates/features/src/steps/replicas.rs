//! `replicas.feature`: the real router spreading requests over an app's replicas and reporting its load, and
//! the real agent adding replicas from that report and replacing them without dropping a request (decision
//! 0035), and learning from how an app's replicas answered how many requests one takes (decision 0170).

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};

use super::builds::ask;
use super::https::ANSWERED_WITHIN;
use super::traffic::{Traffic, reported};
use crate::world::Weft;

/// `clients` at once at `host`, each asking for `path` and its own number again and again until a step ends them.
async fn keep_asking(world: &Weft, clients: u32, host: &str, path: &'static str) -> Traffic {
    let host = super::hosts::scoped_host(world, host).await;
    let state = world.router_state.clone().expect("no server is connected");
    Traffic::keep(clients, move |client| {
        let (state, url) = (Arc::clone(&state), format!("{host}/{path}{client}"));
        async move { ask(state, &url, &[]).await }
    })
}

/// Where the router writes its load, for the agent.
fn load_file(world: &Weft) -> std::path::PathBuf {
    world.agent_data.as_ref().expect("no server is connected").path().join("load.json")
}

/// Keeps `count` slow requests to `host` in flight, once the router reports them all in flight at once.
async fn send_slow_requests(world: &mut Weft, count: u32, host: &str) {
    let slow = keep_asking(world, count, host, "slow/").await;
    let sent = || format!("{count} slow requests at once, {} answered", slow.answered());
    let enough = |report: &weft_contracts::RouterLoad| report.peaks.values().any(|peak| *peak >= count);
    reported(&load_file(world), ANSWERED_WITHIN, sent, enough).await;
    world.traffic.push(slow);
}

/// Sends requests to `host`, `clients` at a time, until the router reports answers that `enough` accepts and `count`
/// were answered; they keep arriving, so that it still does whenever the agent takes its turn. Those that kept arriving
/// before are ended first.
async fn keep_answering(
    world: &mut Weft,
    (count, host, clients): (u64, &str, u32),
    path: &'static str,
    enough: impl Fn(&weft_domain::Answers) -> bool,
) {
    for before in &mut world.traffic {
        before.end().await;
    }
    let traffic = keep_asking(world, clients, host, path).await;
    let sent = || format!("{count} or more sent {clients} at a time, {} answered", traffic.answered());
    reported(&load_file(world), ANSWERED_WITHIN, sent, |report| {
        traffic.answered() >= count && report.answers.values().any(&enough)
    })
    .await;
    world.traffic.push(traffic);
}

/// An HTTP server on `$PORT` that answers one request at a time, each after 0.3 s: long enough that seven waiting
/// (2.1 s) take twice the calm speed the agent is let learn (`CALM_UNDER`), however busy the run was as it learnt it,
/// and short enough that a busy run still answers ten one after another in the router's ten seconds.
fn one_at_a_time() -> String {
    r#"import http.server, os, time

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        time.sleep(0.3)
        body = ("one at a time at " + self.path).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.HTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#
    .to_owned()
}

#[when(regex = r"^the repository \S+ changes to an app that answers one request at a time$")]
fn changes_to_one_at_a_time(world: &mut Weft) {
    let server = one_at_a_time();
    let files = [("Procfile", "web: python3 server.py\n"), ("server.py", server.as_str())];
    world.source.as_ref().expect("no server is connected").commit(&files);
}

/// The calm speed the step below waits for the router to count: seven requests waiting on an app that answers one at a
/// time, each in 0.3 s, take about 2.1 s, so the agent sees them as twice a calm under 0.8 s however the run shaves
/// their wait. A full run's busy moments made the first answers of a fresh app take 0.9 to 1.9 s, then 0.3 s once it
/// settled: counted the moment there were ten, they had the agent learn a calm of 1.15 s, and seven waiting never read
/// as twice that.
const CALM_UNDER: Duration = Duration::from_millis(800);

/// How many more answers than the agent learns from the router must count before the agent reads it: those that
/// leave its ten seconds meanwhile. Counted the moment it reached ten, a slower turn would have read nine, and learnt
/// nothing.
const LEAVING: u64 = 3;

/// `count` requests to `host` and then more, each sent once the last was answered, so no replica ever has two: until
/// the router counts `count` and `LEAVING` more given one at a time, the middle one under `CALM_UNDER`, and on from
/// there. It counts the answers of its last ten seconds, which is all the agent learns an app's calm speed from, and on
/// a busy run ten answers one after another took longer than that (18 s, beside four busy processors).
#[when(regex = r"^(\d+) requests to (\S+) are answered one after another$")]
async fn answered_one_after_another(world: &mut Weft, count: u64, host: String) {
    let calm_under = u64::try_from(CALM_UNDER.as_micros()).unwrap();
    keep_answering(world, (count, &host, 1), "calm/", |answers| {
        answers.answered >= count + LEAVING && answers.busiest_replica == 1 && answers.median_us < calm_under
    })
    .await;
}

/// `count` requests to `host` and then more, from `clients` that each send one once their last is answered: until the
/// router counts at least ten answers (what the agent believes, decision 0170) with a replica as busy as `clients`,
/// the middle one twice as slow as any calm the step above accepts, so not one of the calm answers before them; and
/// on from there.
#[when(regex = r"^(\d+) requests to (\S+) arrive (\d+) at a time$")]
async fn requests_at_a_time(world: &mut Weft, count: u64, host: String, clients: u32) {
    let slower_than = 2 * u64::try_from(CALM_UNDER.as_micros()).unwrap();
    let counted = count.min(weft_domain::MIN_ANSWERED);
    keep_answering(world, (count, &host, clients), "busy/", |answers| {
        answers.answered >= counted && answers.busiest_replica >= clients && answers.median_us >= slower_than
    })
    .await;
}

pub(crate) async fn take_a_turn(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
}

#[when(regex = r"^(\d+) slow requests to (\S+) are in flight$")]
async fn slow_requests_in_flight(world: &mut Weft, count: u32, host: String) {
    send_slow_requests(world, count, &host).await;
}

#[given(regex = r"^(\d+) slow requests to (\S+) were in flight and the server took its next turn$")]
async fn slow_requests_were_in_flight(world: &mut Weft, count: u32, host: String) {
    send_slow_requests(world, count, &host).await;
    take_a_turn(world).await;
    world.traffic.iter().for_each(Traffic::stop);
}

#[when("the server takes its next turn")]
async fn the_server_takes_its_next_turn(world: &mut Weft) {
    take_a_turn(world).await;
}

/// A request 10 ms after each answer until `every request was answered` ends them.
#[given(regex = r"^requests to (\S+) keep arriving$")]
async fn requests_keep_arriving(world: &mut Weft, host: String) {
    let traffic = keep_asking(world, 1, &host, "").await;
    world.traffic.push(traffic);
}

#[then("every request was answered")]
async fn every_request_was_answered(world: &mut Weft) {
    let mut answers = Vec::new();
    for traffic in &mut world.traffic {
        answers.extend_from_slice(traffic.end().await);
    }
    assert!(!answers.is_empty(), "no request was sent");
    let failed: Vec<_> = answers.iter().filter(|(status, _)| *status != 200).collect();
    assert!(failed.is_empty(), "{} of {} requests failed: {failed:?}", failed.len(), answers.len());
}
