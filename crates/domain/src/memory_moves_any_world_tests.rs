//! What holds of the rule in any world.

use proptest::prelude::*;

use super::*;

fn any_kind() -> impl Strategy<Value = Option<Arch>> {
    prop::sample::select(vec![None, Some(Arch::X86_64), Some(Arch::Aarch64)])
}

prop_compose! {
    /// srv_1 to srv_5 as anything may have left them, with moves of others and perhaps its own, spreads and moves that were
    /// cancelled.
    fn any_world()(
        (own_kind, own_mb) in (any_kind(), 512..3072_u64),
        servers in prop::collection::vec((1024..6144_u64, 0..8_u8, 0..8_u8, 0..4_u8, any_kind()), 4),
        others in prop::collection::vec((1..6_u8, 128..1024_u64), 0..4),
        moves in prop::collection::vec((1..6_u8, 1..6_u8, 0..7_usize, 128..1024_u64), 0..3),
        own_move in prop::option::weighted(0.3, (2..6_u8, 0..7_usize, prop::sample::select(vec![1024, 2048_u64]))),
        spreads in prop::collection::vec((prop::sample::select(vec!["shop", "blog"]), 2..6_u8), 0..3),
        cancelled in prop::collection::vec(2..6_u8, 0..3),
    ) -> World {
        let name = |n: u8| format!("srv_{n}");
        let mut world = world(&[]);
        world.server("srv_1").arch = own_kind;
        world.server("srv_1").memory_mb = Some(own_mb);
        for (n, (memory_mb, standing, seen, agent, kind)) in (2..).zip(servers) {
            let mut one = server(&name(n), memory_mb);
            one.standing = if standing == 0 { Standing::Draining } else { Standing::Active };
            one.last_seen = if seen == 0 { Timestamp::from_millis(0) } else { NOW };
            one.takes_memory = agent > 0;
            one.arch = kind;
            world.servers.push(one);
        }
        world.others = others.iter().map(|(n, mb)| placed("blog", &name(*n), *mb)).collect();
        for (n, (from, to, phase, memory_mb)) in moves.into_iter().enumerate() {
            let (project, phase) = (format!("docs_{n}"), MovePhase::ALL[phase]);
            let moved = a_move(&project, (&name(from), &name(to)), phase, 0);
            // The store places an app on its target as it switches.
            let on = if phase.forwards() || phase == MovePhase::Done { &moved.to } else { &moved.from };
            world.others.push(placed(&project, on.as_str(), memory_mb));
            world.moves.push(Move { memory_mb, ..moved });
        }
        if let Some((other, phase, memory_mb)) = own_move {
            let (other, phase) = (name(other), MovePhase::ALL[phase]);
            let ways = if phase.forwards() { (other.as_str(), "srv_1") } else { ("srv_1", other.as_str()) };
            let moved = a_move("shop", ways, phase, 0);
            world.moves.push(Move { memory_mb, cause: MoveCause::Memory, ..moved });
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

    /// With each move under way over, shop where it was: what its own move holds is there for it.
    fn over(mut self) -> Self {
        for moved in std::mem::take(&mut self.moves).iter().filter(|m| m.phase.holds_room()) {
            let its = self.others.iter_mut().find(|p| p.project == moved.project);
            its.into_iter().for_each(|its| its.server = moved.to.clone());
        }
        self
    }

    /// Whether some server holds shop's 2048 MB and takes it, its own included.
    fn has_a_server_for_it(&self) -> bool {
        let takes_it = |s: &ServerRecord| {
            let (here, up) = (s.id == self.app.server, s.standing == Standing::Active && s.last_seen == NOW);
            let runs_it = self.spreads.iter().any(|on| on.project == self.app.project && on.server == s.id);
            let cancelled = self.cancelled.iter().any(|m| m.to == s.id);
            let differs = known_to_differ(self.servers[0].arch, s.arch);
            here || (up && s.takes_memory && !runs_it && !cancelled && !differs)
        };
        self.servers.iter().any(|s| takes_it(s) && self.free_mb(s) >= 2048)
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

    /// Decision 2005: what it promises for after a wait can happen, and is said wherever it can.
    #[test]
    fn it_says_that_shop_moves_once_a_move_is_over_just_where_some_server_would_have_it_then(world in any_world()) {
        let MemoryMove::Stays { why, .. } = world.asked(|s| s.decide()) else { return Ok(()) };
        let said = world.says();
        let awaits = matches!(why, Stays::Moving { .. } | Stays::AwaitsMove { .. });
        if said.starts_with("shop is moving to ") {
            return Ok(());
        }
        let promised = said.ends_with("it moves once the move under way is over");
        prop_assert_eq!(promised, awaits && world.over().has_a_server_for_it(), "{}", said);
    }

    /// "the only server with that much free" and "the servers with that much free" speak of all that take the app.
    #[test]
    fn it_calls_those_it_names_the_only_ones_just_where_no_other_has_room(world in any_world()) {
        let said = world.says();
        // While a move holds it, they are spoken of as they will be.
        let held = world.asked(|s| s.stays_wherever_there_is_room()).is_some();
        let world = if held { world.over() } else { world };
        let of_all = said.contains("the only server with that much free") || said.contains("the servers with that");
        let of_some = said.contains(", which has that much free,") || said.contains(", which have that much free,");
        let takes_it = |s: &&ServerRecord| s.standing == Standing::Active && s.last_seen == NOW;
        let roomy = world.servers[1..].iter().filter(takes_it).filter(|s| world.free_mb(s) >= 2048);
        let unnamed: Vec<_> = roomy.map(|s| s.id.as_str()).filter(|id| !said.contains(id)).collect();
        prop_assert!(!of_all || unnamed.is_empty(), "{unnamed:?} too: {said}");
        prop_assert!(!of_some || !unnamed.is_empty(), "no other: {said}");
    }
}
