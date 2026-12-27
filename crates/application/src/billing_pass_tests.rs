//! One pass over the plans of several teams: their servers are read once for all of them, and each team is still told
//! its own count, read again under its lock (`specs/tla/PlanStanding.tla`).

use super::*;

fn set_to(quantity: u64) -> Result<Passed, PlanError> {
    Ok(Passed { quantity: Some(quantity), moved: None })
}

/// Two teams on the plan, each with one server and paying for one. The world acts for the second.
fn two_on_the_plan() -> (World, [TeamId; 2]) {
    let mut world = World::new();
    let teams = ["team_a", "team_b"].map(|id| TeamId::parse(id).unwrap());
    for (team, server) in teams.iter().zip(["srv_a1", "srv_b1"]) {
        world.team = team.clone();
        world.call_in(server);
        world.checkout().unwrap();
        world.pay();
    }
    assert_eq!(world.pass(), [], "each pays for the one it has");
    (world, teams)
}

fn paid_for(world: &World, team: &TeamId) -> (u64, u64) {
    let kept = block_on(world.plan().billing(team)).unwrap().quantity;
    (kept, world.stripe.subscriptions_for(team)[0].quantity)
}

#[test]
fn one_pass_sets_each_teams_quantity_from_its_own_unretired_servers() {
    let (mut world, [a, b]) = two_on_the_plan();
    for (team, servers) in [(&a, &["srv_a2", "srv_a3", "srv_a4"][..]), (&b, &["srv_b2"])] {
        world.team = team.clone();
        servers.iter().for_each(|server| world.call_in(server));
    }
    retire(&world, "srv_a4");
    assert_eq!(world.pass(), [(a.clone(), set_to(3)), (b.clone(), set_to(2))]);
    assert_eq!((paid_for(&world, &a), paid_for(&world, &b)), ((3, 3), (2, 2)));

    // Only one team's servers change: the other's plan is not touched.
    retire(&world, "srv_a3");
    assert_eq!(world.pass(), [(a.clone(), set_to(2))]);
    assert_eq!((paid_for(&world, &a), paid_for(&world, &b)), ((2, 2), (2, 2)));
    assert_eq!(world.pass(), [], "and nothing is left to set");
}

fn retire(world: &World, server: &str) {
    let server = ServerId::parse(server).unwrap();
    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(block_on(world.servers.stand(&server, active, draining, false)).unwrap());
    assert!(block_on(world.servers.retire(&server)).unwrap());
}

/// What the pass read for all teams only says whom to look at: a server that calls in after that read is paid for.
#[test]
fn the_count_that_decides_is_the_one_under_the_teams_lock() {
    let (world, [_, b]) = two_on_the_plan();
    world.call_in("srv_b2");
    let (team, now) = (b.clone(), world.clock.now());
    // The fake looks once for each team, `team_b` last: the server calls in when the pass has read both.
    world.servers.after_the_next_look(move |servers| {
        servers.after_the_next_look(move |servers| {
            let late = ServerId::parse("srv_b3").unwrap();
            block_on(servers.seen(&late, &team, &AgentReport::new("0.1.0", Some(4096)), now)).unwrap();
        });
    });
    assert_eq!(world.pass(), [(b.clone(), set_to(3))]);
    assert_eq!(paid_for(&world, &b), (3, 3));
}

/// Nothing is told to Stripe on half a list, and no plan counts as read again: the next pass does all of it.
#[test]
fn a_read_of_the_servers_that_fails_leaves_the_pass_to_the_next_one() {
    let (world, [a, b]) = two_on_the_plan();
    world.call_in("srv_b2");
    let subscription = world.subscription();
    world.stripe.set_status(&subscription, "past_due");
    let mut reads = Rereads::default();
    world.servers.fail_list(&a, true);
    let failed = block_on(world.plan().pass(&mut reads));
    assert!(matches!(failed, Err(PlanError::Unavailable(_))), "{failed:?}");
    assert_eq!((paid_for(&world, &a), paid_for(&world, &b)), ((1, 1), (1, 1)));

    world.servers.fail_list(&a, false);
    let moved = block_on(world.plan().billing(&b)).unwrap().standing;
    assert_eq!(moved, PlanStanding::Active, "not read again yet");
    block_on(world.plan().pass(&mut reads)).unwrap();
    assert_eq!(paid_for(&world, &b), (2, 2));
    assert_eq!(block_on(world.plan().billing(&b)).unwrap().standing, PlanStanding::PastDue);
}

#[test]
fn servers_are_read_for_no_team_whose_plan_is_off() {
    let world = World::new();
    world.call_in("srv_a");
    world.checkout().unwrap();
    let before = world.servers.looks();
    assert_eq!(world.pass(), []);
    assert_eq!(world.servers.looks(), before);
}
