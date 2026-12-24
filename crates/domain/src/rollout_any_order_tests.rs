//! What holds whatever servers say and in whatever order they say it.

use proptest::prelude::*;

use super::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A release every server goes back from never gets past the canary stage, whatever the order of claims,
    /// silences and attempts to advance, and however many teams they are; and only two servers ever try it.
    #[test]
    fn a_bad_release_never_passes_its_canary_stage(
        teams in 1u32..6,
        steps in prop::collection::vec((0u32..40, 0u8..3, 0u64..2_000), 0..200),
    ) {
        let mut rollout = Rollout::new("bad", 0);
        let moved = fleet_of(&rollout, 40, teams);
        for (n, action, now) in steps {
            let m = Moved { server: server(n), team: team(n % teams) };
            match action {
                0 if told(&rollout, &m, "1.3.0", &moved, now) == Some(Instruction::Take) => {
                    rollout.took((&m.server, &m.team), "1.3.0", now);
                }
                1 => rollout.heard(&m.server, "1.3.0", Some(("bad", "it did not start")), now),
                _ => rollout.overdue(now, &all_along(now)),
            }
            rollout.settle(&moved, now);
            prop_assert_eq!(rollout.stage, Stage::Canary);
            prop_assert!(rollout.taken().len() <= 2, "{} servers tried it", rollout.taken().len());
        }
    }

    /// Nor does one that runs, and breaks the apps of every server that takes it, however late in its hour each says so.
    #[test]
    fn a_release_that_breaks_every_servers_apps_never_passes_its_canary_stage(
        teams in 1u32..6,
        said_after in prop::collection::vec(0..SOAK_SECONDS, 40),
    ) {
        let mut rollout = Rollout::new("1.4.0", 0);
        let moved = fleet_of(&rollout, 40, teams);
        for now in (0..12 * SOAK_SECONDS).step_by(60) {
            for (m, after) in moved.iter().zip(&said_after) {
                let called = rollout.taken().get(&m.server).and_then(|t| t.healthy_at);
                if called.is_some_and(|called| now + 60 > called + after) {
                    rollout.silent(&m.server, "1.4.0", ("1.4.0", 1), now);
                }
            }
            rollout.settle(&moved, now);
            take_and_run(&mut rollout, &moved, now);
            prop_assert_eq!(rollout.stage, Stage::Canary);
            prop_assert!(rollout.taken().len() <= 2, "{} servers tried it", rollout.taken().len());
        }
    }

    /// Whatever one team's servers say and do, in any order and at any time, no other team's server that runs the
    /// release is told to go back, and every one of theirs gets it.
    #[test]
    fn one_teams_servers_never_decide_for_anothers(
        steps in prop::collection::vec((0u32..4, 0u8..6, 0u64..900), 0..60),
    ) {
        let mut rollout = Rollout::new("1.4.0", 0);
        let moved = fleet_of(&rollout, 12, 3);
        let hostile = team(0);
        let others: Vec<&Moved> = moved.iter().filter(|m| m.team != hostile).collect();
        // Every other server asks for work, runs the release once it took it, and says so.
        let others_ask = |rollout: &mut Rollout, now: u64| {
            for m in &others {
                let runs = if rollout.taken().contains_key(&m.server) { "1.4.0" } else { "1.3.0" };
                assert_ne!(told(rollout, m, runs, &moved, now), Some(Instruction::GoBack), "{}", m.server);
                if told(rollout, m, runs, &moved, now) == Some(Instruction::Take) {
                    rollout.took((&m.server, &m.team), runs, now);
                    rollout.heard(&m.server, "1.4.0", None, now);
                    rollout.settle(&moved, now);
                }
            }
        };
        let mut now = 0;
        for (n, action, later) in steps {
            now += later;
            let s = server(n * 3);
            match action {
                0 | 1 if rollout.instruction((&s, &hostile), "0.0.1", &moved, now) == Some(Instruction::Take) => {
                    rollout.took((&s, &hostile), "0.0.1", now);
                }
                2 => rollout.heard(&s, "0.0.1", Some(("1.4.0", "no")), now),
                3 => rollout.heard(&s, "1.4.0", None, now),
                4 => {
                    rollout.silent(&s, "1.4.0", ("1.4.0", 1), now);
                }
                _ => others_ask(&mut rollout, now),
            }
            rollout.overdue(now, &all_along(now));
            rollout.settle(&moved, now);
            prop_assert!(!rollout.halted);
        }
        // The hostile servers go on calling in and never take it: a stage waits for them an hour beyond the
        // others' own, so two for each server that stands in.
        for _ in 0..60 {
            now += 900;
            rollout.overdue(now, &all_along(now));
            rollout.settle(&moved, now);
            others_ask(&mut rollout, now);
        }
        prop_assert!(others.iter().all(|m| rollout.taken().contains_key(&m.server)), "{:?}", rollout.stage);
    }
}
