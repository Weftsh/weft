//! `servers.feature`: Weft looking at its servers once when the scenario says, in place of its half-minute timer
//! (decision 0074), and at each team's edge, as its own half-minute loop does (decision 0086).

use std::time::Duration;

use cucumber::{given, when};
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use crate::world::Weft;

#[given("Weft looked at its servers")]
#[when("Weft looks at its servers")]
async fn weft_looks_at_its_servers(world: &mut Weft) {
    let probe = super::failover::scenario_routers(world);
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let looked = weft_control_plane::offline::look_at_every_server(state, &probe)
        .await
        .expect("Weft could not look at its servers");
    assert!(looked.unfinished.is_empty(), "{looked:?}");
    super::edge::look_at_the_edge(world).await;
}

/// Its reports wait their turn at a busy control plane, and its claim comes after them (decision 1416).
#[when("the server reports its traffic for two minutes without asking for work")]
async fn reports_and_claims_nothing(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let server = ServerId::parse("srv_1").unwrap();
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::first(), &server);
    for _ in 0..4 {
        world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(30));
        let batch = serde_json::json!({"server": "srv_1", "minutes": []});
        let path = "/v1/agent/metrics".to_owned();
        super::placement::agent_call_with(world, key.clone(), "POST", path, Some(batch)).await;
    }
}
