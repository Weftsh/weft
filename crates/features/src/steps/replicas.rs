//! `replicas.feature`: the real router spreading requests over an app's replicas and reporting its load, and
//! the real agent adding replicas from that report and replacing them without dropping a request (decision
//! 0035), and learning from how an app's replicas answered how many requests one takes (decision 0170).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cucumber::{given, then, when};

use super::builds::ask;
use crate::world::Weft;

/// Sends `count` slow requests to `host` and waits until the router reports them all in flight at once.
async fn send_slow_requests(world: &mut Weft, count: u32, host: &str) {
    let host = super::hosts::scoped_host(world, host).await;
    let state = world.router_state.clone().expect("no server is connected");
    for n in 0..count {
        let state = Arc::clone(&state);
        let url = format!("{host}/slow/{n}");
        world.requests.push(tokio::spawn(async move { ask(state, &url, &[]).await }));
    }
    let since = Instant::now();
    loop {
        let busiest = router_load(world).peaks.values().max().copied().unwrap_or(0);
        if busiest >= count {
            return;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "the router saw {busiest} in flight at most");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The router's newest report of an app's answers that `enough` accepts, waited for (it writes one a second).
async fn answers_reported(
    world: &Weft,
    sent: &str,
    enough: impl Fn(&weft_domain::Answers) -> bool,
) -> weft_domain::Answers {
    let since = Instant::now();
    loop {
        let report = router_load(world);
        if let Some(answers) = report.answers.values().find(|answers| enough(answers)) {
            return *answers;
        }
        assert!(
            since.elapsed() < Duration::from_secs(10),
            "{sent}; the router reported {:?}",
            report.answers
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// What the router last reported of its apps' load, as the agent reads it: nothing before its first report.
fn router_load(world: &Weft) -> weft_contracts::RouterLoad {
    let load = world.agent_data.as_ref().expect("no server is connected").path().join("load.json");
    std::fs::read(&load)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<weft_contracts::RouterLoad>(&bytes).ok())
        .unwrap_or_default()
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

/// `count` requests to `host`, each sent once the last was answered, so no replica ever has two; and then more, the
/// same way, until the router counts `count` and `LEAVING` more given one at a time, the middle one under
/// `CALM_UNDER`. It counts the answers of its last ten seconds, which is all the agent learns an app's calm speed
/// from, and on a busy run ten answers one after another took longer than that (18 s, beside four busy processors).
#[when(regex = r"^(\d+) requests to (\S+) are answered one after another$")]
async fn answered_one_after_another(world: &mut Weft, count: u64, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let state = world.router_state.clone().expect("no server is connected");
    let calm_under = u64::try_from(CALM_UNDER.as_micros()).unwrap();
    let enough = |answers: &weft_domain::Answers| {
        answers.answered >= count + LEAVING && answers.busiest_replica == 1 && answers.median_us < calm_under
    };
    let mut took = Vec::new();
    let since = Instant::now();
    for n in 0.. {
        if n >= count && router_load(world).answers.values().any(enough)
            || since.elapsed() > Duration::from_secs(60)
        {
            break;
        }
        let started = Instant::now();
        let answer = ask(Arc::clone(&state), &format!("{host}/calm/{n}"), &[]).await;
        took.push((answer.0, started.elapsed().as_millis()));
        world.requests.push(tokio::spawn(async move { answer }));
    }
    let sent = format!("{} sent one after another, each answered (status, ms) {took:?}", took.len());
    answers_reported(world, &sent, enough).await;
}

/// `clients` each sending a request as soon as its last is answered, until `count` have been sent; then waits until
/// the router counts at least ten answers (what the agent believes, decision 0170) with a replica as busy as
/// `clients`. Send enough that their answers outlast the router's ten seconds, so what it counts then is theirs
/// alone, not the calm answers before them.
#[when(regex = r"^(\d+) requests to (\S+) arrive (\d+) at a time$")]
async fn requests_at_a_time(world: &mut Weft, count: u64, host: String, clients: u32) {
    let host = super::hosts::scoped_host(world, &host).await;
    let state = world.router_state.clone().expect("no server is connected");
    let left = Arc::new(AtomicU64::new(count));
    let take =
        |left: &AtomicU64| left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok();
    let sending: Vec<_> = (0..clients)
        .map(|client| {
            let (state, host, left) = (Arc::clone(&state), host.clone(), Arc::clone(&left));
            tokio::spawn(async move {
                let mut answers = Vec::new();
                while take(&left) {
                    answers.push(ask(Arc::clone(&state), &format!("{host}/busy/{client}"), &[]).await);
                }
                answers
            })
        })
        .collect();
    let mut answered = Vec::new();
    for client in sending {
        answered.extend(client.await.unwrap());
    }
    let mut statuses: std::collections::BTreeMap<u16, usize> = std::collections::BTreeMap::new();
    for (status, _) in &answered {
        *statuses.entry(*status).or_default() += 1;
    }
    let said = format!("{count} sent {clients} at a time, answered {statuses:?}: {:?}", answered.first());
    for answer in answered {
        world.requests.push(tokio::spawn(async move { answer }));
    }
    let counted = count.min(weft_domain::MIN_ANSWERED);
    answers_reported(world, &said, |answers| {
        answers.answered >= counted && answers.busiest_replica >= clients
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
}

#[when("the server takes its next turn")]
async fn the_server_takes_its_next_turn(world: &mut Weft) {
    take_a_turn(world).await;
}

/// A request every 10 ms until `every request was answered` stops them.
#[given(regex = r"^requests to (\S+) keep arriving$")]
async fn requests_keep_arriving(world: &mut Weft, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let state = world.router_state.clone().expect("no server is connected");
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let traffic = tokio::spawn(async move {
        let mut answers = Vec::new();
        while !stopped.load(Ordering::SeqCst) {
            answers.push(ask(Arc::clone(&state), &format!("{host}/"), &[]).await);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        answers
    });
    world.traffic = Some((stop, traffic));
}

#[then("every request was answered")]
async fn every_request_was_answered(world: &mut Weft) {
    let mut answers = Vec::new();
    for request in world.requests.drain(..) {
        answers.push(request.await.unwrap());
    }
    if let Some((stop, traffic)) = world.traffic.take() {
        stop.store(true, Ordering::SeqCst);
        answers.extend(traffic.await.unwrap());
    }
    assert!(!answers.is_empty(), "no request was sent");
    let failed: Vec<_> = answers.iter().filter(|(status, _)| *status != 200).collect();
    assert!(failed.is_empty(), "{} of {} requests failed: {failed:?}", failed.len(), answers.len());
}
