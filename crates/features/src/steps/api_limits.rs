//! `api-limits.feature`: each caller of the API held to a rate (decision 0184), through the real control plane and CLI,
//! on the scenario's clock.

use cucumber::given;
use weft_domain::RateLimit;

use super::projects::{start_control_plane, weft};
use crate::world::Weft;

/// Started again with a limit on each person and agent token, or on each team's people and agent tokens together, as it
/// was otherwise: before anything else happens in the scenario.
#[given(
    regex = r"^the control plane takes (\d+) requests a minute from each (person and agent token|team's .+ together)$"
)]
async fn takes_this_many_a_minute(world: &mut Weft, requests: u32, whose: String) {
    let limit = Some(RateLimit::new(requests, 60).expect("a limit the control plane takes"));
    if whose == "person and agent token" {
        world.abuse.api.caller = limit;
    } else {
        world.abuse.api.team = limit;
    }
    let open = world.control_plane.as_ref().is_some_and(|state| state.open_sign_up);
    start_control_plane(world, world.github.is_some(), open).await;
}

#[given(regex = r"^the agent is held back from `(.+)`$")]
async fn the_agent_is_held_back(world: &mut Weft, command: String) {
    let (_, token) = world.agent_token.clone().expect("no agent token was made");
    let outcome = weft(world, &command, &token).await;
    assert_eq!(outcome.code, 9, "`{command}` was not held back: {outcome:?}");
    assert!(outcome.stderr.contains("too many requests"), "{}", outcome.stderr);
}
