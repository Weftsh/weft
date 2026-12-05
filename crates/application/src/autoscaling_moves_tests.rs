//! The autoscaler and apps moving off the servers it made (decision 0071).

use weft_domain::{CustomDomain, Move, MoveCause, MoveEvent, MoveId, MovePhase};
use weft_ports::DomainStore;

use super::*;

impl World {
    /// How many apps the autoscaler counts on `server`.
    fn apps_on(&self, server: &ServerId) -> u32 {
        let account = block_on(self.clouds.accounts(&self.team)).unwrap().remove(0);
        let made = block_on(self.clouds.servers(&self.team)).unwrap();
        let records = block_on(self.servers.list(&self.team)).unwrap();
        let placements = block_on(self.servers.placements()).unwrap();
        let moving = block_on(self.servers.moving()).unwrap();
        let pinned = std::collections::BTreeMap::new();
        let pool = pool_of(&account, &made, &records, (&placements, &moving, &pinned), &[], self.clock.now());
        pool.servers.iter().find(|s| &s.id == server).unwrap().apps
    }

    /// A server Weft made, calling in with 4096 MB, running prj_1's production.
    fn made_running_an_app(&self) -> CloudServer {
        let made = self.made_and_called_in(4096);
        let placement = Placement {
            project: ProjectId::parse("prj_1").unwrap(),
            environment: EnvTarget::Production,
            server: made.id.clone(),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
        made
    }
}

#[test]
fn drains_a_server_it_made_that_runs_apps_by_moving_them_to_the_others() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    let entry = world.tick().expect("it acts");
    assert!(entry.done, "{entry:?}");
    assert_eq!(
        entry.what,
        format!(
            "draining {} to remove it: its apps move to the team's other servers, one at a time",
            made.id
        )
    );
    assert_eq!(world.standing(&made.id), Standing::Draining);
    let moving = block_on(world.servers.moving()).unwrap();
    let booked: Vec<_> = moving.iter().map(|m| (m.from.as_str(), m.to.as_str(), m.phase, m.cause)).collect();
    assert_eq!(booked, [(made.id.as_str(), "srv_own", MovePhase::Booked, MoveCause::Autoscaler)]);
    let log = block_on(world.activity.recent(&world.team, 5)).unwrap();
    let said = format!("moving prj_1's production from {} to srv_own", made.id);
    assert!(log.iter().any(|e| e.by == AUTOSCALER && e.what == said), "{log:?}");
    assert_eq!((world.tick(), world.machines()), (None, 1), "kept while its app moves off it");
}

#[test]
fn keeps_a_server_whose_production_a_custom_domain_on_its_address_pins() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    let apex = CustomDomain::parse("shop.example", &[]).unwrap();
    block_on(world.domains.add(&ProjectId::parse("prj_1").unwrap(), &apex)).unwrap();
    assert_eq!(world.tick(), None, "nothing it may move off");
    assert_eq!(world.standing(&made.id), Standing::Active);
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

/// The server an app moved off forwards to it until the move is over: it is not destroyed before (decision 0071).
#[test]
fn destroys_no_server_an_app_has_moved_off_until_its_move_is_over() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096);
    let placement = Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Production,
        server: made.id.clone(),
        memory_mb: 512,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placement)).unwrap();
    block_on(world.servers.stand(&made.id, Standing::Active, Standing::Draining, true)).unwrap();
    let moving = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Production,
        from: made.id.clone(),
        to: id("srv_own"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Autoscaler,
        booked_at: world.clock.now(),
        changed_at: world.clock.now(),
        names_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(moving)).unwrap());
    let step = |event| {
        block_on(world.servers.advance(&MoveId::parse("mov_1").unwrap(), event, world.clock.now(), None))
            .unwrap()
    };
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
        assert!(step(event));
        assert_eq!(world.apps_on(&made.id), 1, "{event:?}: it still forwards");
        assert_eq!(world.tick(), None, "{event:?}");
    }
    assert_eq!((world.machines(), world.standing(&made.id)), (1, Standing::Draining));
    assert!(step(MoveEvent::End));
    assert_eq!(world.apps_on(&made.id), 0);
    let destroyed = world.tick().expect("it acts");
    assert_eq!(destroyed.what, format!("destroyed {} in hetzner", made.id));
}
