//! `servers.feature`: Weft looking at its servers once when the scenario says, in place of its half-minute timer
//! (decision 0074), and at each team's edge, as its own half-minute loop does (decision 0086).

use cucumber::{given, when};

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
