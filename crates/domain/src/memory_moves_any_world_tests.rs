//! What holds of the rule in any world.

use proptest::prelude::*;

use super::*;

fn any_kind() -> impl Strategy<Value = Option<Arch>> {
    prop::sample::select(vec![None, Some(Arch::X86_64), Some(Arch::Aarch64)])
}

prop_compose! {
    /// srv_1 to srv_5 as anything may have left them, with moves of others, spreads and moves that were cancelled.
    fn any_world()(
        own_kind in any_kind(),
        servers in prop::collection::vec((1024..6144_u64, 0..8_u8, 0..8_u8, 0..4_u8, any_kind()), 4),
        others in prop::collection::vec((1..6_u8, 128..1024_u64), 0..4),
        moves in prop::collection::vec((1..6_u8, 1..6_u8, 0..7_usize), 0..3),
        spreads in prop::collection::vec((prop::sample::select(vec!["shop", "blog"]), 2..6_u8), 0..3),
        cancelled in prop::collection::vec(2..6_u8, 0..3),
    ) -> World {
        let name = |n: u8| format!("srv_{n}");
        let mut world = world(&[]);
        world.server("srv_1").arch = own_kind;
        for (n, (memory_mb, standing, seen, agent, kind)) in (2..).zip(servers) {
            let mut one = server(&name(n), memory_mb);
            one.standing = if standing == 0 { Standing::Draining } else { Standing::Active };
            one.last_seen = if seen == 0 { Timestamp::from_millis(0) } else { NOW };
            one.takes_memory = agent > 0;
            one.arch = kind;
            world.servers.push(one);
        }
        world.others = others.iter().map(|(n, mb)| placed("blog", &name(*n), *mb)).collect();
        for (from, to, phase) in moves {
            world.moves.push(a_move("docs", (&name(from), &name(to)), MovePhase::ALL[phase], 0));
        }
        world.spreads = spreads.iter().map(|(app, n)| spread(app, &name(*n))).collect();
        cancelled.iter().for_each(|n| world.cancels(&name(*n), 5));
        world
    }
}

proptest! {
    #[test]
    fn a_server_it_names_has_the_figure_free_and_may_take_it(world in any_world()) {
        let MemoryMove::To { server, memory_mb } = world.asked(|s| s.decide()) else { return Ok(()) };
        let there = world.servers.iter().find(|s| s.id == server).unwrap();
        prop_assert!(server != id("srv_1") && there.standing == Standing::Active && there.last_seen == NOW);
        prop_assert!(there.takes_memory && !busy(&server, &world.moves));
        prop_assert!(!world.cancelled.iter().any(|m| m.to == server));
        prop_assert!(!known_to_differ(world.servers[0].arch, there.arch));
        prop_assert!(!world.spreads.iter().any(|s| s.project == world.app.project && s.server == server));
        let placed = world.others.iter().filter(|p| p.server == server).map(|p| p.memory_mb);
        let booked = world.moves.iter().filter(|m| m.to == server && m.phase.holds_room()).map(|m| m.memory_mb);
        let spread = world.spreads.iter().filter(|s| s.server == server).map(|s| s.memory_mb);
        let held: u64 = placed.chain(booked).chain(spread).sum();
        prop_assert!(memory_mb == 2048 && there.memory_mb.unwrap() >= held + memory_mb);
    }

    /// What it tells the person to do is enough: each server whose agent is to be updated holds the app after that.
    #[test]
    fn each_server_with_an_older_agent_that_it_names_would_do_once_updated(world in any_world()) {
        let MemoryMove::Stays { why: Stays::OlderAgents(ids), .. } = world.asked(|s| s.decide()) else {
            return Ok(());
        };
        for older in ids {
            let updated = world.clone().with(|w| w.server(older.as_str()).takes_memory = true);
            let decided = updated.asked(|s| s.decide());
            let there = match &decided {
                MemoryMove::To { server, .. } | MemoryMove::Stays { why: Stays::AwaitsMove { server }, .. } => server,
                MemoryMove::Stays { .. } => return Err(TestCaseError::fail(format!("{older}: {decided:?}"))),
            };
            prop_assert_eq!(there, &older);
        }
    }
}
