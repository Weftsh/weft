//! How long a turn takes to learn whose the servers are is no part of the time it has to begin on them (#1383).

use super::*;

type Place<'a> = Option<tokio::sync::SemaphorePermit<'a>>;

/// The one place there is, had again once whoever waits for it now has had it.
async fn after_those_waiting<'a>(places: &'a Places, had: Place<'a>) -> Place<'a> {
    tokio::join!(places.place(), async { drop(had) }).0
}

/// A control plane with one place for its loops, where the keys of `srv_1` and `srv_2`, both acme's, are due.
async fn two_due() -> (State, Places, TeamId) {
    let (mut state, _, acme, servers) = one_due().await;
    installed(&state, &servers, "srv_2", "198.51.100.2", &acme).await;
    let places = Places::among(5);
    state.database.loop_places = places.clone();
    (state, places, acme)
}

/// A turn that knows which keys are due, and waits to ask whose the first is for the place that is had here.
async fn asking_whose<'a>(
    state: &State,
    places: &'a Places,
    stopping: Stopping,
) -> (tokio::task::JoinHandle<usize>, Place<'a>) {
    let had = places.place().await;
    let state = state.clone();
    let turning = tokio::spawn(async move { turn(&state, &stopping).await });
    tokio::task::yield_now().await;
    (turning, after_those_waiting(places, had).await)
}

/// However long it takes to learn whose the servers are, every one of them can still be begun on.
#[tokio::test(start_paused = true)]
async fn a_turn_that_learns_late_whose_the_servers_are_gives_up_every_key() {
    let (state, places, _) = two_due().await;
    let (turning, had) = asking_whose(&state, &places, running()).await;
    tokio::time::sleep(STARTS_WITHIN).await;
    drop(had);
    assert_eq!(turning.await.unwrap(), 2);
}

/// From when it knows whose they are, the time to begin runs.
#[tokio::test(start_paused = true)]
async fn servers_that_wait_too_long_once_their_teams_are_known_keep_their_keys() {
    let (state, places, acme) = two_due().await;
    let (turning, mut had) = asking_whose(&state, &places, running()).await;
    for _ in ["srv_1", "srv_2"] {
        had = after_those_waiting(&places, had).await;
    }
    tokio::time::sleep(STARTS_WITHIN).await;
    drop(had);
    assert_eq!(turning.await.unwrap(), 0);
    assert!(held(&state, "srv_1", &acme).await && held(&state, "srv_2", &acme).await);
    assert_eq!(turn(&state, &running()).await, 2, "the next turn's");
}

#[tokio::test(start_paused = true)]
async fn a_control_plane_stopped_as_a_turn_asks_whose_the_servers_are_forgets_no_key() {
    let (state, places, acme) = two_due().await;
    let (asks, stopping) = tokio::sync::watch::channel(false);
    let (turning, mut had) = asking_whose(&state, &places, stopping).await;
    // The first server's team is known by now, and the second's is not.
    had = after_those_waiting(&places, had).await;
    asks.send_replace(true);
    assert_eq!(turning.await.unwrap(), 0, "it waits for a place still");
    drop(had);
    assert!(held(&state, "srv_1", &acme).await && held(&state, "srv_2", &acme).await);
}
