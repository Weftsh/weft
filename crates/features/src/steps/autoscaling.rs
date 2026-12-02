//! `autoscaling.feature`: the control plane's autoscaler, looking at the pool once when the scenario says, in
//! place of its half-minute timer, against the fake cloud.

use cucumber::when;

use crate::world::Weft;

#[when("the autoscaler looks at the pool")]
async fn the_autoscaler_looks(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let entry =
        weft_control_plane::autoscaler::autoscale_once(state).await.expect("the autoscaler could not look");
    // "added srv_x in hetzner": the server it made, for the steps that look at it.
    let added = entry.filter(|e| e.done).and_then(|e| e.what.strip_prefix("added ").map(str::to_owned));
    world.made_by_autoscaler = added.and_then(|rest| rest.split_whitespace().next().map(str::to_owned));
}
