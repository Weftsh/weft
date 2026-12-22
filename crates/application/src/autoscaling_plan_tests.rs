//! What the autoscaler does for a team whose plan holds it to so many servers (decision 0087).

use weft_domain::NeedsPlan;

use super::*;

/// A team that needs the plan for a third server is told so once, and nothing is made in its cloud: whether the look
/// began with its two servers there, or one was added while it ran and the store refused the third.
#[test]
fn holds_back_a_server_the_teams_plan_does_not_cover_and_says_so_once() {
    let full = ServerCap { most: 0, why: NeedsPlan::ThirdServer };
    for plan in [Err(NeedsPlan::ThirdServer), Ok(Some(full))] {
        let mut world = World::new(1024, "4", ScalingMode::On);
        world.plan = plan;
        world.place("prj_1", 1000);
        let entry = world.tick().expect("it says");
        assert_eq!(
            (entry.what.as_str(), entry.done),
            (
                "held back from adding a server in hetzner: A third server needs a plan: $5 a month with 2 servers, \
                 $3 for each after (weft billing checkout)",
                false
            )
        );
        assert_eq!(world.machines(), 0);
        assert_eq!(world.tick(), None, "the same again is not written twice");
    }
}

/// A team with room under its cap has its server added as one on a plan does.
#[test]
fn adds_a_server_a_team_without_a_plan_has_room_for() {
    let mut world = World::new(1024, "4", ScalingMode::On);
    world.plan = Ok(Some(ServerCap { most: 2, why: NeedsPlan::ThirdServer }));
    world.place("prj_1", 1000);
    assert!(world.tick().expect("it acts").done);
    assert_eq!(world.machines(), 1);
}
