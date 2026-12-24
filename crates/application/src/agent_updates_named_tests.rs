//! Which release is rolled out: the one a control plane names, and the one named last where several run at once
//! (`specs/tla/AgentRelease.tla`).

use super::*;

/// A control plane of its own on the world's stores, naming `release` since it started.
struct Plane<'a> {
    world: &'a World,
    release: &'static str,
    listening: Mutex<Listening>,
}

impl World {
    fn names(&self, release: &'static str) -> Plane<'_> {
        Plane { world: self, release, listening: Mutex::default() }
    }
}

impl Plane<'_> {
    fn updates(&self) -> AgentUpdates<'_, MemoryRollouts, MemoryServers, ManualClock> {
        AgentUpdates { release: self.release, listening: &self.listening, ..self.world.updates() }
    }

    /// Each of `servers` on `runs` claims; the ones told to take a release, with which.
    fn tells(&self, servers: &[ServerId], runs: &str) -> Vec<(ServerId, String)> {
        self.world.called_in(servers, runs);
        let team = TeamId::first();
        let claims = servers.iter().filter_map(|server| {
            let calling = Calling {
                server,
                team: &team,
                runs,
                updates_itself: true,
                went_back: None,
                unanswered: false,
                apps_silent: None,
            };
            let told = block_on(self.updates().heard(calling)).unwrap()?;
            (told.instruction == Instruction::Take).then(|| (server.clone(), told.release))
        });
        claims.collect()
    }

    fn overview(&self) -> RolloutOverview {
        block_on(self.updates().overview()).unwrap()
    }
}

/// A world of twenty servers on 1.3.0, whose canary took 1.4.0, went back from it, and halted it or was told to.
fn halted(by_the_switch: bool) -> (World, Vec<ServerId>) {
    let (world, servers) = (world(), fleet(20));
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    if by_the_switch {
        block_on(world.updates().halt()).unwrap();
    } else {
        assert_eq!(world.claim(&canary[0], "1.3.0", Some(("1.4.0", "it did not start"))), None);
    }
    assert!(world.stopped().is_some());
    (world, servers)
}

#[test]
fn a_halted_release_is_rolled_out_afresh_once_another_is_named_and_then_it_again() {
    for by_the_switch in [true, false] {
        let (world, servers) = halted(by_the_switch);
        let restarted = world.names("1.4.0");
        assert!(
            restarted.tells(&servers, "1.3.0").is_empty(),
            "a restart that names it again undoes no halt"
        );
        assert!(restarted.overview().stopped.is_some());
        let before = world.names("1.3.0");
        assert!(before.tells(&servers, "1.3.0").is_empty(), "every server is back on it");
        assert_eq!(before.overview().rollout, None, "it has nobody to move");
        let again = world.names("1.4.0");
        let told = again.tells(&servers, "1.3.0");
        assert_eq!(told.len(), 1, "the canary, as at first");
        assert_eq!(told[0].1, "1.4.0");
        assert_eq!(again.overview().stopped, None);
        assert_eq!(again.overview().rollout.unwrap().taken().len(), 1);
    }
}

/// The control plane that a new one takes over from hears claims until it stops. It names the release that was halted.
#[test]
fn a_control_plane_gives_way_to_the_release_another_named_after_it() {
    let (world, servers) = halted(true);
    let next = world.names("1.3.0");
    assert!(next.tells(&servers[..1], "1.3.0").is_empty());
    let told = |servers: &[ServerId], runs| servers.iter().filter_map(|s| world.claim(s, runs, None)).count();
    assert_eq!(told(&servers, "1.3.0"), 0, "the halted release stays halted");
    assert_eq!(world.names("1.5.0").tells(&servers, "1.3.0").len(), 1);
    // Claims for the release named last, on whichever control plane they are heard.
    let old = world.updates();
    let overview = block_on(old.overview()).unwrap();
    assert_eq!((overview.release.as_str(), overview.stopped), ("1.5.0", None));
    let took = overview.rollout.unwrap().taken().keys().next().unwrap().clone();
    world.claim(&took, "1.5.0", None);
    world.passes(weft_domain::SOAK_SECONDS - 60, &took, "1.5.0");
    world.called_in(&servers, "1.3.0");
    world.passes(60, &took, "1.5.0");
    assert_eq!(world.names("1.5.0").overview().rollout.unwrap().stage, Stage::Early, "and it counts");
    // And so does the kill switch.
    assert_eq!(block_on(old.halt()).unwrap().release, "1.5.0");
    assert!(next.overview().stopped.is_some(), "every control plane says so");
    assert!(next.tells(&servers, "1.3.0").is_empty());
}

/// Named long ago with nobody to move, a release gives the first there is its hour from then: its turn does not go to
/// whichever asks.
#[test]
fn the_first_server_to_move_goes_in_its_turn_however_long_there_was_none() {
    let (world, servers) = (world(), fleet(21));
    let (runs_it, late) = servers.split_last().unwrap();
    world.passes(3 * 3_600, runs_it, "1.4.0");
    world.called_in(late, "1.3.0");
    let first = world.names("1.4.0").overview().moved[0].server.clone();
    let other = late.iter().find(|server| **server != first).unwrap();
    assert_eq!(world.claim(other, "1.3.0", None), None);
    assert_eq!(world.claim(&first, "1.3.0", None), Some(Instruction::Take));
}
