//! `freeze.feature`: idle previews frozen by the server's router and agent, and woken by a request.

use std::time::Duration;

use cucumber::{given, when};

use crate::world::Weft;

/// The router's idle check runs every few seconds on a server; here it runs before and after the quiet
/// spell, so every app on the server has been seen when it starts.
#[given(regex = r"^nobody opens anything on the server for (\d+) minutes$")]
#[when(regex = r"^nobody opens anything on the server for (\d+) minutes$")]
async fn nobody_opens_anything(world: &mut Weft, minutes: u64) {
    let router = world.router_state.clone().expect("no server is connected");
    router.freeze_idle_apps().await;
    world
        .clock
        .as_ref()
        .expect("the control plane is not running")
        .advance(Duration::from_secs(minutes * 60));
    router.freeze_idle_apps().await;
}
