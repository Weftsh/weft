//! `replicas.feature`: the real router spreading requests over an app's replicas and reporting its load, and
//! the real agent adding replicas from that report and replacing them without dropping a request (decision
//! 0035).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cucumber::{given, then, when};

use super::builds::ask;
use crate::world::Weft;

/// Sends `count` slow requests to `host` and waits until the router reports them all in flight at once.
async fn send_slow_requests(world: &mut Weft, count: u32, host: &str) {
    let state = world.router_state.clone().expect("no server is connected");
    for n in 0..count {
        let state = Arc::clone(&state);
        let url = format!("{host}/slow/{n}");
        world.requests.push(tokio::spawn(async move { ask(state, &url, &[]).await }));
    }
    let load = world.agent_data.as_ref().expect("no server is connected").path().join("load.json");
    let since = Instant::now();
    loop {
        let busiest = std::fs::read(&load)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<weft_contracts::RouterLoad>(&bytes).ok())
            .and_then(|report| report.peaks.values().max().copied())
            .unwrap_or(0);
        if busiest >= count {
            return;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "the router saw {busiest} in flight at most");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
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
