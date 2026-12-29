//! That each server has its own minute in the waits of the pool. The clock is the test's own (`start_paused`), and the
//! servers are played: what each says reaches the control plane's stores at the second the test gives it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::time::Instant;
use weft_control_plane::{AppState, InMemory};
use weft_domain::{AgentReport, ServerApps, ServerId, TeamId};
use weft_ports::{AppStateStore as _, Clock as _, ServerStore as _};

use super::{WITHIN, call_in, say_again};
use crate::steps::held::Call;
use crate::world::Weft;

const SERVERS: [&str; 3] = ["srv_1", "srv_2", "srv_3"];

async fn control_plane() -> (Weft, AppState<InMemory>) {
    let mut world = Weft::default();
    crate::steps::projects::start_control_plane(&mut world, false, false).await;
    let state = *world.control_plane.clone().unwrap();
    (world, state)
}

async fn calls(state: &AppState<InMemory>, id: &str) {
    let report = AgentReport::new("1.0.0", Some(1024));
    let now = state.clock.now();
    assert!(state.servers.seen(&ServerId::parse(id).unwrap(), &TeamId::first(), &report, now).await.unwrap());
}

async fn says(state: &AppState<InMemory>, id: &str) {
    let server = ServerId::parse(id).unwrap();
    let said = ServerApps { server, at: state.clock.now(), apps: Vec::new(), tls: Default::default() };
    state.app_states.record(&TeamId::first(), said).await.unwrap();
}

/// #1998: "srv_2 did not call in again", with 40 copies of a scenario at once on 4 processors.
#[tokio::test(start_paused = true)]
async fn servers_that_each_call_in_within_a_minute_are_waited_for_however_long_all_take() {
    let (_world, state) = control_plane().await;
    let played = state.clone();
    let servers = tokio::spawn(async move {
        for id in SERVERS {
            tokio::time::sleep(Duration::from_secs(40)).await;
            calls(&played, id).await;
        }
    });
    let since = Instant::now();
    assert_eq!(call_in(&state, &SERVERS).await, Ok(()));
    assert_eq!(since.elapsed().as_secs(), 120);
    servers.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_server_that_never_calls_in_fails_the_step_a_minute_after_the_last_that_did() {
    let (_world, state) = control_plane().await;
    let played = state.clone();
    let servers = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(40)).await;
        calls(&played, "srv_1").await;
        // One that goes on calling in is no other that came.
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            calls(&played, "srv_1").await;
        }
    });
    let since = Instant::now();
    let said = call_in(&state, &SERVERS[..2]).await;
    assert_eq!(said, Err("srv_2 did not call in again".to_owned()));
    assert_eq!(since.elapsed().as_secs(), 40 + WITHIN.as_secs());
    servers.abort();
}

/// Has the scenario's time pass, and counts how often.
fn passing(world: &Weft) -> (Arc<AtomicUsize>, impl Fn(Duration)) {
    let (clock, passed) = (Arc::clone(world.clock.as_ref().unwrap()), Arc::new(AtomicUsize::new(0)));
    let counts = Arc::clone(&passed);
    let passes = move |by| {
        clock.advance(by);
        counts.fetch_add(1, Ordering::SeqCst);
    };
    (passed, passes)
}

/// Each server says what it serves for the first time 40 seconds after the one before it, and from then on every few
/// milliseconds, so the last look of all finds the words of every one.
#[tokio::test(start_paused = true)]
async fn servers_that_each_say_what_they_serve_within_a_minute_are_waited_for_however_long_all_take() {
    let (world, state) = control_plane().await;
    let (passed, passes) = passing(&world);
    let played = state.clone();
    let servers = tokio::spawn(async move {
        let since = Instant::now();
        loop {
            for (id, first) in SERVERS.into_iter().zip([40, 80, 120]) {
                if since.elapsed().as_secs() >= first {
                    says(&played, id).await;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let since = Instant::now();
    let said = say_again(&world, (&[], &SERVERS), Duration::from_secs(660), passes).await;
    assert_eq!(said, Ok(()));
    assert_eq!(since.elapsed().as_secs(), 120);
    assert!(passed.load(Ordering::SeqCst) > 1, "no more time passed for those that were quiet");
    servers.abort();
}

/// The calls of the servers have limits of their own, so what they take is not taken from what the servers say.
#[tokio::test(start_paused = true)]
async fn a_server_that_never_says_what_it_serves_fails_the_step_a_minute_after_the_last_call() {
    let (world, state) = control_plane().await;
    let (_, passes) = passing(&world);
    let played = state.clone();
    let servers = tokio::spawn(async move {
        for id in ["srv_1", "srv_2"] {
            tokio::time::sleep(Duration::from_secs(40)).await;
            calls(&played, id).await;
        }
        loop {
            calls(&played, "srv_1").await;
            calls(&played, "srv_2").await;
            says(&played, "srv_1").await;
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });
    let since = Instant::now();
    let both = &SERVERS[..2];
    let said = say_again(&world, (both, both), Duration::from_secs(660), passes).await;
    assert_eq!(said, Err("{\"srv_2\"} did not say again what it serves, or had no answer".to_owned()));
    // The calls of the later rounds take a few of its milliseconds each.
    let after = since.elapsed().checked_sub(Duration::from_secs(80)).unwrap();
    assert!((60..70).contains(&after.as_secs()), "it waited {after:?}");
    servers.abort();
}

/// #2014: a round's calls are left out of the minute, and there is a round for every half second of it, so without an end
/// to what they leave out a server that says nothing failed the step after eleven minutes.
#[tokio::test(start_paused = true)]
async fn a_server_that_calls_in_and_says_nothing_fails_the_step_however_long_the_later_calls_take() {
    let (world, state) = control_plane().await;
    let (passed, passes) = passing(&world);
    let servers = tokio::spawn(async move {
        // The first calls take more than a minute together, and every one of them is in time.
        let (mut rounds, mut each) = (0, Duration::from_secs(40));
        loop {
            while passed.load(Ordering::SeqCst) == rounds {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            for id in &SERVERS[..2] {
                tokio::time::sleep(each).await;
                calls(&state, id).await;
            }
            (rounds, each) = (rounds + 1, Duration::from_millis(2500));
            says(&state, "srv_1").await;
        }
    });
    let since = Instant::now();
    let both = &SERVERS[..2];
    let said = say_again(&world, (both, both), Duration::from_secs(660), passes).await;
    assert_eq!(said, Err("{\"srv_2\"} did not say again what it serves, or had no answer".to_owned()));
    let after = since.elapsed().checked_sub(Duration::from_secs(80)).unwrap();
    assert!((120..=130).contains(&after.as_secs()), "it waited {after:?}");
    servers.abort();
}

/// `srv_1` says what it serves every few milliseconds, and the control plane answers from second `answered` on.
async fn says_again_answered_at(answered: u64) -> (Result<(), String>, u64) {
    let (world, state) = control_plane().await;
    let (_, passes) = passing(&world);
    let call = world.serving.as_ref().unwrap().words().begins("srv_1");
    let server = tokio::spawn(async move {
        let (since, mut call) = (Instant::now(), Some(call));
        loop {
            says(&state, "srv_1").await;
            if since.elapsed().as_secs() >= answered {
                call.take().into_iter().for_each(Call::answer);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let since = Instant::now();
    let said = say_again(&world, (&[], &SERVERS[..1]), Duration::from_secs(660), passes).await;
    server.abort();
    (said, since.elapsed().as_secs())
}

#[tokio::test(start_paused = true)]
async fn a_server_has_said_what_it_serves_only_once_it_was_answered() {
    assert_eq!(says_again_answered_at(40).await, (Ok(()), 40));
    let never = "{\"srv_1\"} did not say again what it serves, or had no answer".to_owned();
    assert_eq!(says_again_answered_at(u64::MAX).await, (Err(never), WITHIN.as_secs()));
}
