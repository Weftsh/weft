//! A change to where a team's apps run and the entry that tells of it are written in one step (`TellsOfThePool`): where
//! the entry cannot be written the change is not made, and whoever asks again makes it and tells it.

use weft_adapter_fakes::{MemoryAbuse, MemoryDeployments};

use super::*;
use crate::unrouted_moves::Unrouted;

impl World {
    /// Each server's standing, each app's server and each move's phase.
    fn holds(&self) -> (Vec<Standing>, Vec<String>, Vec<(String, MovePhase)>) {
        let servers = block_on(self.servers.list(&self.team)).unwrap();
        let placed = block_on(self.servers.placements()).unwrap();
        let moves = block_on(self.servers.moving()).unwrap();
        (
            servers.iter().map(|s| s.standing).collect(),
            placed.iter().map(|p| format!("{} on {}", p.project, p.server)).collect(),
            moves.iter().map(|m| (m.project.to_string(), m.phase)).collect(),
        )
    }
}

/// Asks for `change` of what `world` makes while nothing can be written in the log, and again once it can: the entries
/// the second adds.
fn told_or_not_made(
    world: impl Fn() -> World,
    change: impl Fn(&World) -> Result<(), MoveError>,
) -> Vec<String> {
    let untold = world();
    let (held, said) = (untold.holds(), untold.log());
    untold.activity.refuse_for(&untold.team);
    let refused = change(&untold);
    assert!(matches!(refused, Err(MoveError::Unavailable(_))), "{refused:?}");
    assert_eq!(untold.holds(), held, "nothing changed that nobody is told of");
    assert_eq!(untold.log(), said);
    let world = world();
    change(&world).unwrap();
    assert_ne!(world.holds(), held);
    world.log().split_off(said.len())
}

/// `pool()` with docs's move off srv_1 booked, and taken as far as `steps`.
fn moving_docs(steps: &[(&str, MoveStep)]) -> World {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for (from, step) in steps {
        assert!(world.report(from, &docs, step.clone()));
    }
    world
}

const THROUGH: [(&str, MoveStep); 3] =
    [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)];

#[test]
fn a_drain_is_begun_with_its_entry_or_not_at_all() {
    let drained = |server: &'static str| move |world: &World| world.drain(server).map(|_| ());
    assert_eq!(told_or_not_made(pool, drained("srv_3")), ["octocat: drained srv_3, which runs no apps ()"]);
    let moving = told_or_not_made(pool, drained("srv_1"));
    assert_eq!(moving, ["octocat: moving docs's production from srv_1 to srv_2 (srv_1 is draining)"]);
}

#[test]
fn a_drain_is_stopped_with_its_entry_or_goes_on() {
    let undrain = |world: &World| block_on(world.moving().undrain("srv_1", "octocat")).map(|_| ());
    let stopped = told_or_not_made(|| moving_docs(&[]), undrain);
    assert!(stopped[0].starts_with("octocat: stopped draining srv_1 ("), "{stopped:?}");
}

#[test]
fn a_move_is_cancelled_with_its_entry_and_the_drain_stopped_in_one_step() {
    let failed = |world: &World| {
        let docs = block_on(world.servers.moving()).unwrap().remove(0).id;
        let why = MoveStep::Failed("no repository".to_owned());
        block_on(world.moving().report(&server("srv_2"), &docs, why)).map(|_| ())
    };
    let stopped = told_or_not_made(|| moving_docs(&[]), failed);
    assert_eq!(
        stopped,
        [
            "drain: stopped moving docs's production to srv_2: it stays on srv_1 (srv_2 could not stage its build: no \
          repository; srv_1 takes apps again)"
        ]
    );
}

#[test]
fn a_move_ends_with_its_entry_and_the_next_is_booked_with_its_own() {
    let step = |world: &World| block_on(world.moving().step(false)).map(|_| ());
    let over = || {
        let world = moving_docs(&THROUGH);
        block_on(world.moving().undrain("srv_1", "octocat")).unwrap();
        step(&world).unwrap();
        world.clock.advance(Duration::from_secs(11 * 60));
        world
    };
    let ended = told_or_not_made(over, step);
    assert_eq!(
        ended,
        ["drain: moved docs's production from srv_1 to srv_2 (it runs there, and the names point there)"]
    );
    let next = told_or_not_made(|| moving_docs(&THROUGH), step);
    assert_eq!(next, ["drain: moving shop's production from srv_1 to srv_2 (srv_1 is draining)"]);
}

#[test]
fn a_drain_whose_next_app_fits_nowhere_is_stopped_with_its_entry_or_goes_on() {
    let full = || {
        let world = moving_docs(&THROUGH);
        for id in ["srv_2", "srv_3"] {
            world.connected(id, 256);
        }
        world
    };
    let stopped = told_or_not_made(full, |world| block_on(world.moving().step(true)).map(|_| ()));
    assert!(
        stopped[0].starts_with("drain: stopped draining srv_1 (shop's production fits on no"),
        "{stopped:?}"
    );
}

#[test]
fn a_move_goes_on_without_its_servers_word_with_an_entry_or_waits() {
    let unreported = || {
        let world = moving_docs(&THROUGH[..2]);
        world.clock.advance(weft_domain::START_DEADLINE);
        world.connected("srv_2", 4096);
        world
    };
    let started = told_or_not_made(unreported, |world| block_on(world.moving().step(true)).map(|_| ()));
    assert_eq!(
        started[0],
        "drain: docs's production moved to srv_2, where it has not started (15 minutes since it left srv_1; its logs \
         say why)"
    );
}

#[test]
fn a_move_of_an_app_that_runs_nothing_ends_with_its_entry_or_waits() {
    let carried = |world: &World| {
        let (deployments, abuse) = (MemoryDeployments::default(), MemoryAbuse::default());
        let unrouted = Unrouted { deployments: &deployments, abuse: &abuse, bucket: false };
        block_on(world.moving().carry_unrouted(unrouted)).map(|_| ())
    };
    let ended = told_or_not_made(|| moving_docs(&THROUGH), carried);
    assert_eq!(
        ended,
        [
            "drain: moved docs's production from srv_1 to srv_2 (nothing of it runs: it has no deployment that worked)"
        ]
    );
}
