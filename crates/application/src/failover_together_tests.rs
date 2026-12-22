//! A pass over many teams' servers at once: neither one team's silence nor its trouble is another's.

use super::*;

/// Thirty servers of one team that fell silent, each holding an app: asked in turn, each took the probe's whole wait
/// before the next team's failed server was looked at.
#[test]
fn asks_every_quiet_server_together_so_one_teams_silent_ones_hold_up_no_other_team() {
    let mut world = World::new();
    world.team = TeamId::parse("team_quiet").unwrap();
    for n in 0..30 {
        let (id, app) = (format!("srv_quiet{n}"), format!("quiet{n}"));
        world.calls(&id, Some(&format!("203.0.113.{}", 100 + n)));
        world.runs(&app, EnvTarget::Production, &id);
    }
    world.team = TeamId::first();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    *world.routers.together.lock().unwrap() = 31;
    let passed = world.pass();
    assert_eq!(passed.len(), 31);
    let shop = passed.iter().position(|failed| !failed.moved.is_empty());
    assert_eq!(shop.map(|at| passed[at].server.as_str()), Some("srv_a"));
    assert!(shop < Some(2), "each team's first is seen to before any team's second");
}

#[test]
fn a_server_that_cannot_be_seen_through_keeps_no_other_from_its_own() {
    let mut world = World::new();
    for (team, failed, room) in [("team_a", "srv_1", "srv_2"), ("team_b", "srv_3", "srv_4")] {
        world.team = TeamId::parse(team).unwrap();
        world.calls(failed, Some("203.0.113.1"));
        world.runs(&format!("app-{failed}").replace('_', "-"), EnvTarget::Production, failed);
        world.calls(room, Some("198.51.100.2"));
    }
    world.clock.advance(Duration::from_secs(31));
    for (team, room) in [("team_a", "srv_2"), ("team_b", "srv_4")] {
        world.team = TeamId::parse(team).unwrap();
        world.calls(room, Some("198.51.100.2"));
    }
    world.activity.refuse_for(&TeamId::parse("team_a").unwrap());
    let passed = world.pass();
    assert_eq!(passed.len(), 2);
    assert!(passed[0].unfinished.as_deref().is_some_and(|why| why.contains("told to refuse")), "{passed:?}");
    assert!(passed[0].moved.is_empty(), "nothing of it moved that its team could not be told of");
    assert_eq!(world.placed(), ["app-srv-1 production on srv_1", "app-srv-3 production on srv_4"]);
    assert_eq!((passed[1].moved.len(), &passed[1].unfinished), (1, &None));
}
