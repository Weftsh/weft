//! What a look makes of servers that have not said that they have their part in the edge (the model's `ToldFirst`); and a
//! change of the edge whose entry in the activity log cannot be written (`specs/tla/StepTold.tla`).

use super::*;

impl World {
    /// Edge mode on with three servers, the roomiest first, of which these say nothing of their part in the edge.
    fn untold(servers: &[usize]) -> Self {
        let mut world = Self::reached();
        world.untold = servers.to_vec();
        world.call(&[0, 1, 2]);
        world
    }
}

#[test]
fn an_address_that_must_move_passes_over_a_standby_that_has_not_said_it_has_its_part() {
    let world = World::untold(&[1]);
    world.later(60, &[1, 2]);
    assert_eq!(world.passed(), (Some(2), Some(1)), "and a standby that is fit stays it");
}

#[test]
fn a_team_whose_agents_are_all_older_fails_over_as_before() {
    let world = World::untold(&[0, 1, 2]);
    world.later(60, &[1, 2]);
    assert_eq!(world.passed(), (Some(1), Some(2)));
    let world = World::untold(&[0, 1, 2]);
    world.answer(&[1, 2]).later(600, &[]);
    assert_eq!(world.passed(), (Some(1), None), "with no agent calling too");
}

#[test]
fn a_holder_that_calls_and_has_not_said_it_keeps_the_address() {
    let world = World::untold(&[0]);
    world.later(600, &[0, 1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)));
}

#[test]
fn a_quiet_holder_that_answers_gives_the_address_only_to_a_server_that_has_said_it() {
    let mut world = World::untold(&[0, 1, 2]);
    world.answer(&[0]).later(600, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)), "nobody has said it");
    assert_eq!(world.routers.asked(), [url(0)], "it is asked on every pass");
    world.untold = vec![0, 1];
    world.later(5, &[1, 2]);
    assert_eq!(world.passed(), (Some(2), Some(1)));
    assert!(world.last_said().ends_with("'s agent has not called for 5 minutes"), "{}", world.last_said());

    let world = World::untold(&[0, 1, 2]);
    world.answer(&[0]).later(600, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)));
    world.answer(&[]);
    assert_eq!(world.passed(), (Some(1), Some(2)), "its router does not answer: one is taken all the same");
    let world = World::untold(&[0, 1, 2]);
    world.answer(&[0]).later(600, &[1, 2]);
    world.drain(0);
    assert_eq!(world.passed(), (Some(1), Some(2)), "nor does one that drains keep it");
}

#[test]
fn while_no_agent_calls_a_holder_without_its_part_gives_the_address_to_one_that_has_it_after_five_minutes() {
    let world = World::untold(&[0, 1]);
    world.answer(&[0, 1, 2]).later(299, &[]);
    assert_eq!(world.passed(), (Some(0), None), "not before");
    world.later(1, &[]);
    assert_eq!(world.passed(), (Some(2), None));
    let (old, new) = (world.id(0), world.id(2));
    assert_eq!(
        world.last_said(),
        format!(
            "{new} took the edge address 95.217.0.50 from {old}: {old}'s agent has not called for 5 minutes"
        )
    );
    let world = World::untold(&[1]);
    world.answer(&[0, 1, 2]).later(600, &[]);
    assert_eq!(world.passed(), (Some(0), None), "a holder that has its part stays");
}

/// It answers nobody's question yet, as no agent could call while no control plane ran.
#[test]
fn a_control_plane_that_has_just_started_leaves_a_holder_without_its_part_alone() {
    let mut world = World::untold(&[0, 1]);
    world.clock.advance(Duration::from_secs(600));
    world.started = world.clock.now();
    world.later(5, &[2]);
    assert_eq!(world.passed(), (Some(0), Some(2)));
    world.later(55, &[2]);
    assert_eq!(world.passed(), (Some(2), None));
}

/// How often the log says something that `says` finds.
fn said(world: &World, says: impl Fn(&str) -> bool) -> usize {
    let entries = block_on(world.activity.recent_by(&world.team, EDGE, 100)).unwrap();
    entries.iter().filter(|entry| says(&entry.what)).count()
}

#[test]
fn an_address_stays_until_the_team_can_be_told_that_it_moved() {
    let world = World::untold(&[]);
    world.drain(0);
    world.call(&[0, 1, 2]);
    let before = block_on(world.edge().get()).unwrap().unwrap();
    world.activity.fail_next_word();
    let look = Look::of(world.rows().unwrap(), world.started);
    let untold = block_on(world.edge().choose(&look, &Answers::new()));
    assert!(matches!(untold, Err(EdgeError::Unavailable(_))), "{untold:?}");
    assert_eq!(block_on(world.edge().get()).unwrap(), Some(before), "it is where it was");
    let moved = |what: &str| what.contains("took the edge address");
    assert_eq!(said(&world, moved), 0);
    let told = world.choose();
    assert_eq!(world.pair(), (Some(world.id(1)), Some(world.id(2))), "the next look moves it");
    assert_eq!((told.len(), said(&world, moved)), (1, 1), "{told:?}");
    assert_eq!(told[0].what, world.last_said());
    assert!(world.choose().is_empty());
    assert_eq!(said(&world, moved), 1, "and it is told once");
}

#[test]
fn edge_mode_stays_on_until_the_team_can_be_told_that_it_is_off() {
    let world = World::untold(&[]);
    let before = block_on(world.edge().get()).unwrap().unwrap();
    world.activity.fail_next_word();
    let untold = block_on(world.edge().disable());
    assert!(matches!(untold, Err(EdgeError::Unavailable(_))), "{untold:?}");
    assert_eq!(block_on(world.edge().get()).unwrap(), Some(before), "it is on as it was");
    let off = |what: &str| what.starts_with("edge mode is off");
    assert_eq!(said(&world, off), 0);
    assert!(!block_on(world.edge().disable()).unwrap().on(), "asked again");
    assert_eq!(said(&world, off), 1);
    block_on(world.edge().disable()).unwrap();
    assert_eq!(said(&world, off), 1, "off already, it tells nobody again");
}
