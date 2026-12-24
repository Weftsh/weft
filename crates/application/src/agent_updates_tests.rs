use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRollouts, MemoryServers};
use weft_domain::{AgentReport, Instruction, Rollout, ServerId, Stage, TeamId};
use weft_ports::{RolloutStore, RolloutStoreError, ServerStore};
use weft_testkit::block_on;

use super::*;

#[path = "agent_updates_named_tests.rs"]
mod named;
#[path = "agent_updates_silent_tests.rs"]
mod silent;

const UNANSWERED: &str = "no claim was answered";

struct World<R = MemoryRollouts> {
    rollouts: R,
    servers: MemoryServers,
    clock: ManualClock,
    listening: Mutex<Listening>,
}

fn world() -> World {
    with_store(MemoryRollouts::default())
}

fn with_store<R>(rollouts: R) -> World<R> {
    World {
        rollouts,
        servers: MemoryServers::default(),
        clock: ManualClock::at(1_000_000_000),
        listening: Mutex::default(),
    }
}

fn server(n: usize) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

impl<R: RolloutStore> World<R> {
    fn updates(&self) -> AgentUpdates<'_, R, MemoryServers, ManualClock> {
        AgentUpdates {
            rollouts: &self.rollouts,
            servers: &self.servers,
            clock: &self.clock,
            release: "1.4.0",
            listening: &self.listening,
        }
    }

    /// `server` claims work on agent `runs`, as the control plane hears it: a heartbeat, then the rollout.
    fn claim(&self, server: &ServerId, runs: &str, went_back: Option<(&str, &str)>) -> Option<Instruction> {
        self.claim_as(server, runs, true, went_back)
    }

    fn claim_as(
        &self,
        server: &ServerId,
        runs: &str,
        updates_itself: bool,
        went_back: Option<(&str, &str)>,
    ) -> Option<Instruction> {
        let report = AgentReport { updates_itself, ..AgentReport::new(runs, None) };
        block_on(self.servers.seen(server, &TeamId::first(), &report, self.clock.now())).unwrap();
        let unanswered = went_back.is_some_and(|(_, why)| why == UNANSWERED);
        let team = &TeamId::first();
        let calling =
            Calling { server, team, runs, updates_itself, went_back, unanswered, apps_silent: None };
        block_on(self.updates().heard(calling)).unwrap().map(|told| told.instruction)
    }

    /// `seconds` go by with `server` asking for work each minute, as every server the control plane hears does.
    fn passes(&self, seconds: u64, server: &ServerId, runs: &str) {
        for _ in 0..seconds / 60 {
            self.clock.advance(Duration::from_secs(60));
            self.claim(server, runs, None);
        }
    }

    /// `ran` run the release for the hour their stage waits, while `others` call in on 1.3.0.
    fn an_hour_passes(&self, ran: &[ServerId], others: &[ServerId]) {
        self.passes(weft_domain::SOAK_SECONDS - 60, &ran[0], "1.4.0");
        self.called_in(others, "1.3.0");
        self.called_in(ran, "1.4.0");
        self.passes(60, &ran[0], "1.4.0");
    }

    /// Every one of `servers` has called in on `runs`, as each did on its last claim.
    fn called_in(&self, servers: &[ServerId], runs: &str) {
        for server in servers {
            let report = AgentReport { updates_itself: true, ..AgentReport::new(runs, None) };
            block_on(self.servers.seen(server, &TeamId::first(), &report, self.clock.now())).unwrap();
        }
    }

    /// Every one of `servers` claims on `runs`; the ones told to take the release.
    fn every_claim(&self, servers: &[ServerId], runs: &str) -> Vec<ServerId> {
        servers.iter().filter(|s| self.claim(s, runs, None) == Some(Instruction::Take)).cloned().collect()
    }

    /// Why no server takes the release any more, as the operator sees it.
    fn stopped(&self) -> Option<String> {
        block_on(self.updates().overview()).unwrap().stopped
    }

    fn rollout(&self) -> Rollout {
        block_on(self.updates().overview()).unwrap().rollout.expect("a rollout has started")
    }
}

fn fleet(count: usize) -> Vec<ServerId> {
    (0..count).map(server).collect()
}

#[test]
fn tells_the_canary_first_and_each_later_stage_once_the_one_before_ran_the_release_for_an_hour() {
    let world = world();
    let servers = fleet(20);
    world.called_in(&servers, "1.3.0");
    let told = world.every_claim(&servers, "1.3.0");
    assert_eq!(told.len(), 1, "the canary is 1% of 20, at least one");
    assert_eq!(world.every_claim(&servers, "1.3.0"), told, "told again until it runs it, and nobody else");
    let waiting = || block_on(world.updates().overview()).unwrap().waiting.unwrap_or_default();
    let not_yet = "1 server(s) in this stage do not run the release yet, and it moves on an hour after the last of them does";
    assert_eq!(waiting(), not_yet);
    assert_eq!(world.claim(&told[0], "1.4.0", None), None);
    let rest: Vec<ServerId> = servers.into_iter().filter(|s| *s != told[0]).collect();
    world.passes(18 * 60, &told[0], "1.4.0");
    let left = "1 server(s) in this stage have not run the release for an hour yet: it moves on in 42 minutes at the \
                earliest";
    assert_eq!(waiting(), left);
    world.passes(41 * 60, &told[0], "1.4.0");
    world.called_in(&rest, "1.3.0");
    assert!(world.every_claim(&rest, "1.3.0").is_empty(), "59 minutes");
    world.passes(60, &told[0], "1.4.0");
    let early = world.every_claim(&rest, "1.3.0");
    assert_eq!((early.len(), world.rollout().stage), (1, Stage::Early), "10% of 20: the canary and one more");
    assert_eq!(world.claim(&early[0], "1.4.0", None), None);
    let last: Vec<ServerId> = rest.into_iter().filter(|s| *s != early[0]).collect();
    world.passes(59 * 60, &early[0], "1.4.0");
    world.called_in(&last, "1.3.0");
    assert!(world.every_claim(&last, "1.3.0").is_empty(), "59 minutes");
    world.passes(60, &early[0], "1.4.0");
    assert_eq!(world.every_claim(&last, "1.3.0"), last, "the rest");
}

#[test]
fn moves_no_server_installed_on_the_release_nor_one_that_cannot_update_itself() {
    let world = world();
    assert_eq!(world.claim(&server(1), "1.4.0", None), None);
    assert_eq!(world.claim_as(&server(2), "1.3.0", false, None), None);
    let overview = block_on(world.updates().overview()).unwrap();
    assert_eq!(overview.rollout, None, "nothing has moved, so nothing was saved");
    assert!(overview.moved.is_empty());
    let stuck: Vec<&str> = overview.cannot_update.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(stuck, ["srv_2"], "to be installed again");
}

/// A release that fixes the router is not on a server whose router could not move to it, though its agent runs it: that
/// server read as healthy, and nothing said otherwise. One still moving is given the time to.
#[test]
fn names_the_servers_whose_router_did_not_move_with_their_agent() {
    let world = world();
    let calls = |server: &ServerId, router: Option<&str>| {
        let router_version = router.map(str::to_owned);
        let report = AgentReport { updates_itself: true, router_version, ..AgentReport::new("1.4.0", None) };
        block_on(world.servers.seen(server, &TeamId::first(), &report, world.clock.now())).unwrap();
    };
    let apart = || -> Vec<(String, String)> {
        let overview = block_on(world.updates().overview()).unwrap();
        overview.routers_apart.into_iter().map(|(server, router)| (server.id.to_string(), router)).collect()
    };
    assert_eq!(world.claim(&server(1), "1.3.0", None), Some(Instruction::Take));
    calls(&server(1), Some("1.3.0"));
    calls(&server(2), Some("1.4.0"));
    calls(&server(3), None);
    assert!(apart().is_empty(), "it has only just taken the release");
    world.clock.advance(Duration::from_secs(TAKE_WITHIN_SECONDS));
    for (n, router) in [(1, Some("1.3.0")), (2, Some("1.4.0")), (3, None)] {
        calls(&server(n), router);
    }
    assert_eq!(apart(), [("srv_1".to_owned(), "1.3.0".to_owned())]);
    calls(&server(1), Some("1.4.0"));
    assert!(apart().is_empty(), "it moved");
}

#[test]
fn halts_when_a_server_goes_back_from_the_release_and_sends_back_those_that_took_it() {
    let world = world();
    let servers = fleet(300);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    assert_eq!(canary.len(), 3);
    assert_eq!(world.claim(&canary[0], "1.4.0", None), None, "healthy");
    assert_eq!(world.claim(&canary[1], "1.3.0", Some(("1.4.0", "it did not start"))), None);
    let why = world.stopped().unwrap_or_default();
    assert!(why.ends_with("did not run 1.4.0: it did not start"), "{why}");
    assert_eq!(world.claim(&canary[0], "1.4.0", None), Some(Instruction::GoBack));
    let never = servers.iter().find(|s| !canary.contains(s)).unwrap();
    assert_eq!(world.claim(never, "1.3.0", None), None, "a halted release reaches nobody");
    assert_eq!(world.claim(&canary[0], "1.3.0", None), None, "back, and told nothing more");
}

#[test]
fn the_kill_switch_halts_the_rollout_and_sends_back_those_that_took_it() {
    let world = world();
    let servers = fleet(20);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    let overview = block_on(world.updates().halt()).unwrap();
    assert_eq!(overview.stopped.as_deref(), Some("halted with `weft agents halt`"));
    assert_eq!(world.claim(&canary[0], "1.4.0", None), Some(Instruction::GoBack));
    assert!(world.every_claim(&servers, "1.3.0").is_empty());
    assert_eq!(block_on(world.updates().halt()).unwrap().rollout.unwrap(), world.rollout(), "pressed once");
}

#[test]
fn halts_a_release_before_any_server_takes_it() {
    let world = world();
    assert!(block_on(world.updates().halt()).unwrap().rollout.unwrap().halted);
    assert!(world.every_claim(&fleet(20), "1.3.0").is_empty());
}

#[test]
fn counts_a_server_that_took_the_release_and_went_quiet_for_ten_minutes_as_unhealthy() {
    let world = world();
    let servers = fleet(20);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    let other = servers.iter().find(|s| !canary.contains(s)).unwrap();
    world.passes(TAKE_WITHIN_SECONDS - 60, other, "1.3.0");
    assert_eq!(world.stopped(), None);
    world.passes(60, other, "1.3.0");
    let why = world.stopped().unwrap_or_default();
    assert!(why.contains("has not called in on it within ten minutes"), "{why}");
}

/// Four servers took the release and the first runs it; then the control plane was away for so many minutes.
fn away_for(minutes: u64) -> (World, Vec<ServerId>) {
    let world = world();
    let servers = fleet(4);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    assert_eq!(world.claim(&canary[0], "1.4.0", None), None);
    let rest: Vec<ServerId> = servers.into_iter().filter(|s| !canary.contains(s)).collect();
    world.an_hour_passes(&canary, &rest);
    assert_eq!(world.every_claim(&rest, "1.3.0"), rest, "the last stage reaches the rest");
    world.clock.advance(Duration::from_secs(minutes * 60));
    (world, [canary, rest].concat())
}

#[test]
fn holds_its_own_absence_against_no_server() {
    let (world, servers) = away_for(11);
    assert_eq!(world.claim(&servers[0], "1.4.0", None), None, "it runs the release, and keeps it");
    assert_eq!(world.stopped(), None, "the others had nobody to call");
    assert_eq!(world.claim(&servers[1], "1.4.0", None), None);
    let back = Some(("1.4.0", UNANSWERED));
    assert_eq!(world.claim(&servers[2], "1.3.0", back), Some(Instruction::Take), "offered it again");
    assert_eq!(world.claim(&servers[2], "1.4.0", None), None);
    // One that never comes back is judged by the ten minutes there was a control plane to call.
    world.passes(TAKE_WITHIN_SECONDS, &servers[0], "1.4.0");
    let why = world.stopped().unwrap_or_default();
    assert!(why.contains(servers[3].as_str()), "{why}");
}

#[test]
fn a_release_that_cannot_call_in_halts_as_before_while_the_control_plane_is_there() {
    let (world, servers) = away_for(0);
    world.passes(360, &servers[0], "1.4.0");
    assert_eq!(world.claim(&servers[2], "1.3.0", Some(("1.4.0", UNANSWERED))), None);
    let why = world.stopped().unwrap_or_default();
    assert!(why.ends_with("did not run 1.4.0: no claim was answered"), "{why}");
}

/// A stage waits for every server that called in while the rollout ran, not for the first few to call once the control
/// plane is back.
#[test]
fn passes_no_stage_by_the_servers_that_call_first_after_it_was_away() {
    let world = world();
    let servers = fleet(40);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    assert_eq!(world.claim(&canary[0], "1.4.0", None), None);
    let rest: Vec<ServerId> = servers.iter().filter(|s| !canary.contains(s)).cloned().collect();
    world.an_hour_passes(&canary, &rest);
    assert_eq!(world.rollout().stage, Stage::Early, "4 of the 40, before the rest");
    world.clock.advance(Duration::from_secs(TAKE_WITHIN_SECONDS + 60));
    assert_eq!(world.claim(&canary[0], "1.4.0", None), None);
    assert_eq!(world.rollout().stage, Stage::Early);
    assert_eq!(world.every_claim(&servers, "1.3.0").len(), 3);
}

#[test]
fn reaches_every_server_at_the_last_stage_and_leaves_a_finished_rollout_alone() {
    let world = world();
    let servers = fleet(4);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0");
    assert_eq!(world.claim(&canary[0], "1.4.0", None), None);
    let rest: Vec<ServerId> = servers.iter().filter(|s| !canary.contains(s)).cloned().collect();
    world.an_hour_passes(&canary, &rest);
    for s in world.every_claim(&rest, "1.3.0") {
        assert_eq!(world.claim(&s, "1.4.0", None), None);
    }
    let rollout = world.rollout();
    assert_eq!(rollout.stage, Stage::All);
    assert_eq!(rollout.taken().len(), 4, "every server took it");
    assert!(world.every_claim(&servers, "1.4.0").is_empty());
}

/// A new release's first stage waits for a server that calls in and never asks for work, but from when the first server
/// asked about it: a rollout nobody has taken yet is kept, so how long it has waited is.
#[test]
fn passes_over_a_server_that_never_asks_for_work_after_an_hour() {
    let world = world();
    let servers = fleet(4);
    world.called_in(&servers, "1.3.0");
    let order = block_on(world.updates().overview()).unwrap().moved;
    let asks: Vec<ServerId> = order.iter().skip(1).map(|m| m.server.clone()).collect();
    assert!(world.every_claim(&asks, "1.3.0").is_empty(), "the canary is {}", order[0].server);
    world.clock.advance(Duration::from_secs(weft_domain::QUIET_SECONDS));
    world.called_in(&servers, "1.3.0");
    assert_eq!(world.every_claim(&asks, "1.3.0").len(), 1, "another takes its place");
}

/// A store in which another control plane presses the kill switch between this one's read and its first save.
struct KilledBetween {
    inner: MemoryRollouts,
    killed: AtomicBool,
}

impl RolloutStore for KilledBetween {
    async fn current(&self) -> Result<Option<(Rollout, u64)>, RolloutStoreError> {
        self.inner.current().await
    }

    async fn save(&self, rollout: &Rollout, revision: Option<u64>) -> Result<Option<u64>, RolloutStoreError> {
        if !self.killed.swap(true, Ordering::SeqCst) {
            let stored = self.inner.current().await?.map(|(r, _)| r);
            let mut theirs =
                stored.unwrap_or_else(|| Rollout::new(rollout.version.clone(), rollout.started_at));
            theirs.kill();
            self.inner.save(&theirs, revision).await?;
        }
        self.inner.save(rollout, revision).await
    }
}

#[test]
fn never_tells_a_server_to_take_a_release_another_control_plane_halted_in_the_meantime() {
    let world =
        with_store(KilledBetween { inner: MemoryRollouts::default(), killed: AtomicBool::new(false) });
    assert_eq!(world.claim(&server(1), "1.3.0", None), None, "read again after losing the save: halted");
    let (stored, _) = block_on(world.rollouts.current()).unwrap().unwrap();
    assert!(stored.halted);
    assert!(stored.taken().is_empty(), "the server is not recorded as having taken it, and was not told to");
}

/// An agent that cannot read its routing table asks for a release alone, which is no heartbeat, for as long as it takes:
/// its server left the fleet ten minutes in, and as the only one it is the first the release reaches.
#[test]
fn a_server_gone_quiet_that_asks_for_a_release_alone_is_told_of_it() {
    let world = world();
    world.called_in(&[server(1)], "1.3.0");
    world.clock.advance(Duration::from_secs(TAKE_WITHIN_SECONDS + 1));
    let team = TeamId::first();
    let calling = Calling {
        server: &server(1),
        team: &team,
        runs: "1.3.0",
        updates_itself: true,
        went_back: None,
        unanswered: false,
        apps_silent: None,
    };
    let told = block_on(world.updates().heard(calling)).unwrap().map(|told| told.instruction);
    assert_eq!(told, Some(Instruction::Take));
    let other = Calling { server: &server(2), updates_itself: false, ..calling };
    assert_eq!(
        block_on(world.updates().heard(other)).unwrap(),
        None,
        "one that cannot take it is told nothing"
    );
}
