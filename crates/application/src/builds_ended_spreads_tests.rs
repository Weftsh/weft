//! What a deploy's memory changes of its production's spreads as it is handed out, and that the team's log says of each it
//! ends (decision 1028, `specs/tla/SpreadEnded.tla`).

use weft_adapter_fakes::{MemoryActivity, MemoryServers};
use weft_domain::{Spread, SpreadEvent, SpreadPhase};
use weft_ports::{ActivityStore, SpreadStore};

use super::*;

/// shop's production, live on s1, serves on `on` too, which has `memory_mb` in all.
fn serves_on(world: &World, on: &str, memory_mb: u64, takes_memory: bool) {
    let report = AgentReport { takes_memory, ..AgentReport::new("0.5.0", Some(memory_mb)) };
    let made_at = world.clock.now();
    block_on(world.servers.seen(&server(on), &TeamId::first(), &report, made_at)).unwrap();
    let (team, project, phase) = (TeamId::first(), project().id, SpreadPhase::Starting);
    let spread = Spread {
        team,
        project: project.clone(),
        server: server(on),
        memory_mb: 512,
        phase,
        made_at,
        left_at: None,
    };
    assert!(block_on(world.servers.spread(spread, Timestamp::from_millis(0))).unwrap());
    assert!(block_on(world.servers.advance_spread(&project, &server(on), SpreadEvent::Serve)).unwrap());
}

/// Decisions 0178 and 0029: each spread that ends for a deploy is in the log, with why, whatever becomes of the claim after
/// that (`SpreadEndedMC.must-fail-claimed.cfg`).
#[test]
fn a_claim_says_which_spreads_the_deploys_memory_changed_and_the_log_why_one_ended_also_if_it_fails_after() {
    let left =
        |on: &str, why: &str| ("weft".to_owned(), format!("shop's production leaves {on}"), why.to_owned());
    let why = [
        left("s3", "a deploy sets 2048 MB aside for it, and s3 has room for 1024 MB"),
        left(
            "s4",
            "a deploy sets 2048 MB aside for it, and s4's agent is from before memory settings and would give it less",
        ),
    ];
    for fails in [false, true] {
        let activity = MemoryActivity::default();
        let world = World { servers: MemoryServers::beside(&activity), ..World::new() };
        let (world, _) = live_in(world, 8192, &[project()]);
        serves_on(&world, "s2", 2048, true);
        serves_on(&world, "s3", 1024, true);
        serves_on(&world, "s4", 4096, false);
        let (_, job) = deployed(&world, &project(), "main");
        let ours = [shop("2048", "default")];
        let claims =
            || block_on(world.builds().claim_for(&server("s1"), &TeamId::first(), false, &ours, true));
        let said = || {
            let mut entries = block_on(activity.recent(&TeamId::first(), 10)).unwrap();
            entries.reverse();
            entries.into_iter().map(|entry| (entry.by, entry.what, entry.why)).collect::<Vec<_>>()
        };
        let mut changed = Vec::new();
        if fails {
            world.jobs.fail_claims(true);
            let failed = claims().unwrap_err();
            assert!(matches!(failed.error, crate::BuildError::Queue(_)), "{failed}");
            assert_eq!(said(), why, "right after the hand-out");
            changed = failed.spreads;
            world.jobs.fail_claims(false);
        }
        let claim = claims().unwrap();
        assert_eq!(claim.job.map(|given| given.id), Some(job));
        changed.extend(claim.spreads);
        assert_eq!(changed.len(), 3, "each once, and s2 gets what the home has: {changed:?}");
        assert_eq!(said(), why, "once");
        assert_eq!(claims().unwrap().spreads, [], "nothing is handed out");
    }
}
