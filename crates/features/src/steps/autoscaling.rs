//! `autoscaling.feature`: the control plane's autoscaler, looking at the pool once when the scenario says, in
//! place of its half-minute timer, against the fake cloud.

use cucumber::{given, when};

use super::clouds::created;
use super::placement::ask_for_work;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[when("the autoscaler looks at the pool")]
async fn the_autoscaler_looks(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    // As its timer does: a look at every team's pool. The scenarios' clouds are the operator's team's.
    let looks = weft_control_plane::autoscaler::autoscale_every_team(state).await;
    let mut entry = None;
    for (_, look) in looks {
        let look = look.expect("the autoscaler could not look");
        assert!(look.failed.is_empty(), "the autoscaler could not do part of it: {:?}", look.failed);
        entry = entry.or(look.wrote.into_iter().next());
    }
    // "added srv_x in hetzner": the server it made, for the steps that look at it.
    let added = entry.filter(|e| e.done).and_then(|e| e.what.strip_prefix("added ").map(str::to_owned));
    world.made_by_autoscaler = added.and_then(|rest| rest.split_whitespace().next().map(str::to_owned));
}

#[given(expr = "the server Weft made calls in with {int} MB")]
#[when(expr = "the server Weft made calls in with {int} MB")]
async fn the_made_server_calls_in(world: &mut Weft, memory_mb: u64) {
    let id = created(world);
    world.other_servers.push((id.clone(), memory_mb));
    assert_eq!(ask_for_work(world, &id).await.job, None, "it calls in before there is anything for it");
}

#[given("the server Weft made asks for work")]
#[when("the server Weft made asks for work")]
async fn the_made_server_asks_for_work(world: &mut Weft) {
    let id = created(world);
    world.claimed = Some(ask_for_work(world, &id).await);
}

#[when("I try to destroy the server Weft made")]
async fn try_to_destroy_it(world: &mut Weft) {
    let command = format!("weft servers destroy {}", created(world));
    let outcome = weft(world, &command, TOKEN).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}
