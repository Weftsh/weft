//! The autoscaler and apps moving off the servers it made (decision 0071).

use weft_domain::{Move, MoveCause, MoveEvent, MoveId, MovePhase};

use super::*;

impl World {
    /// How many apps the autoscaler counts on `server`.
    fn apps_on(&self, server: &ServerId) -> u32 {
        let account = block_on(self.clouds.accounts(&self.team)).unwrap().remove(0);
        let made = block_on(self.clouds.servers(&self.team)).unwrap();
        let records = block_on(self.servers.list(&self.team)).unwrap();
        let placements = block_on(self.servers.placements()).unwrap();
        let moving = block_on(self.servers.moving()).unwrap();
        let pool = pool_of(&account, &made, &records, (&placements, &moving), &[], self.clock.now());
        pool.servers.iter().find(|s| &s.id == server).unwrap().apps
    }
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
