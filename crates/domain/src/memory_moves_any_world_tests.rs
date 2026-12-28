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

impl World {
    /// What `server` has beyond what is placed, booked and spread there.
    fn free_mb(&self, server: &ServerRecord) -> u64 {
        let placed = self.others.iter().filter(|p| p.server == server.id).map(|p| p.memory_mb);
        let booked =
            self.moves.iter().filter(|m| m.to == server.id && m.phase.holds_room()).map(|m| m.memory_mb);
        let spread = self.spreads.iter().filter(|s| s.server == server.id).map(|s| s.memory_mb);
        server.memory_mb.unwrap().saturating_sub(placed.chain(booked).chain(spread).sum())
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
        prop_assert!(memory_mb == 2048 && world.free_mb(there) >= memory_mb);
    }

    /// What it tells the person to do is enough: each server whose agent is to be updated holds the app after that.
    #[test]
    fn each_server_with_an_older_agent_that_it_names_would_do_once_updated(world in any_world()) {
        let MemoryMove::Stays { why: Stays::OlderAgents(these), .. } = world.asked(|s| s.decide()) else {
            return Ok(());
        };
        for older in these.servers {
            let updated = world.clone().with(|w| w.server(older.as_str()).takes_memory = true);
            let decided = updated.asked(|s| s.decide());
            let there = match &decided {
                MemoryMove::To { server, .. } | MemoryMove::Stays { why: Stays::AwaitsMove { server }, .. } => server,
                MemoryMove::Stays { .. } => return Err(TestCaseError::fail(format!("{older}: {decided:?}"))),
            };
            prop_assert_eq!(there, &older);
        }
    }
    /// "the only server with that much free" and "the servers with that much free" speak of all that take the app.
    #[test]
    fn it_calls_those_it_names_the_only_ones_just_where_no_other_has_room(world in any_world()) {
        let said = world.says();
        let of_all = said.contains("the only server with that much free") || said.contains("the servers with that");
        let of_some = said.contains(", which has that much free,") || said.contains(", which have that much free,");
        let takes_it = |s: &&ServerRecord| s.standing == Standing::Active && s.last_seen == NOW;
        let roomy = world.servers[1..].iter().filter(takes_it).filter(|s| world.free_mb(s) >= 2048);
        let unnamed: Vec<_> = roomy.map(|s| s.id.as_str()).filter(|id| !said.contains(id)).collect();
        prop_assert!(!of_all || unnamed.is_empty(), "{unnamed:?} too: {said}");
        prop_assert!(!of_some || !unnamed.is_empty(), "no other: {said}");
    }
}
