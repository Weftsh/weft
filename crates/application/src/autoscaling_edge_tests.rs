//! A server leaving the pool while the team's edge address is on it, or on its way there (decision 0086,
//! `EdgeAddressToldMC.must-fail-retired` and `must-fail-arriving`): retired, its agent is given no routing table any
//! more, so it would refuse every app deployed since while visitors went on arriving there.

use weft_domain::edge::with_a_part;
use weft_ports::{EdgeStore, EdgeWritten, ProviderError};

use super::*;
use crate::edge::Edge;
use crate::server_removal::tests::{marketplace, serves};
use crate::{Answers, EdgeRows, Look};

impl World {
    /// Edge mode on, with one server Weft made for each of `memory`, the holder first and the standby after it.
    fn on_the_edge(memory: &[u64]) -> (Self, Vec<CloudServer>) {
        let world = Self::new(16_384, "4", ScalingMode::On);
        let made = memory.iter().map(|mb| {
            let server = world.made_and_called_in(*mb);
            let report = AgentReport { edge_ready: true, ..AgentReport::new("0.1.0", Some(*mb)) };
            block_on(world.servers.seen(&server.id, &world.team, &report, world.clock.now())).unwrap();
            server
        });
        let made: Vec<CloudServer> = made.collect();
        block_on(world.edge().enable(&world.cloud, CloudKind::Hetzner)).unwrap();
        assert_eq!(world.routed_to(), Some(made[0].id.clone()));
        (world, made)
    }

    fn edge(
        &self,
    ) -> Edge<'_, MemoryServers, MemoryClouds, MemoryActivity, TestSealer, SequentialIds, ManualClock> {
        Edge {
            team: &self.team,
            servers: &self.servers,
            clouds: &self.clouds,
            activity: &self.activity,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &self.clock,
            published: false,
        }
    }

    /// A pass over the edge, whatever its provider answers.
    fn passes(&self) {
        let edge = self.edge();
        let read = block_on(EdgeRows::all(&self.servers, &self.clouds, &self.clock)).unwrap().remove(0);
        let look = Look::of(read, Timestamp::from_millis(0));
        block_on(edge.choose(&look, &Answers::new())).unwrap();
        let _ = block_on(edge.bring_provider(&self.cloud));
    }

    fn routed_to(&self) -> Option<ServerId> {
        let routed = self.cloud.addresses().first()?.routed_to.clone()?;
        let mut made = block_on(self.clouds.servers(&self.team)).unwrap().into_iter();
        made.find(|m| m.machine.as_ref().is_some_and(|id| id.as_str() == routed)).map(|m| m.id)
    }

    fn drains(&self, server: &CloudServer) {
        let (from, to) = (Standing::Active, Standing::Draining);
        assert!(block_on(self.servers.stand(&server.id, from, to, false)).unwrap());
    }

    /// Whether `server`'s agent is given tables, with a part in the edge.
    fn is_told(&self, server: &CloudServer) -> bool {
        let records = block_on(self.servers.list(&self.team)).unwrap();
        let edge = block_on(self.servers.edge(&self.team)).unwrap().unwrap();
        let made = block_on(self.clouds.servers(&self.team)).unwrap();
        self.standing(&server.id) != Standing::Retired
            && with_a_part(&edge, &records, &made).contains(&server.id)
    }

    fn removes(&self, server: &CloudServer) -> Result<(), AutoscaleError> {
        block_on(self.autoscaling().remove(&self.cloud, server))
    }

    /// The move to the second server of three runs as that one drains and the third is named: the address is at the
    /// first still, and arrives at the second next.
    fn arriving_at_the_second() -> (Self, Vec<CloudServer>) {
        let (world, made) = Self::on_the_edge(&[8192, 4096, 2048]);
        world.cloud.take_time_to_move();
        world.drains(&made[0]);
        world.passes();
        world.drains(&made[1]);
        world.passes();
        assert_eq!(world.routed_to().as_ref(), Some(&made[0].id));
        (world, made)
    }
}

fn is_in_the_edge(outcome: &Result<(), AutoscaleError>) -> bool {
    matches!(outcome, Err(AutoscaleError::Clouds(CloudError::InEdge { .. })))
}

#[test]
fn an_old_holder_is_told_where_the_apps_run_until_the_provider_has_moved_the_address() {
    let (world, made) = World::on_the_edge(&[8192, 4096]);
    world.cloud.fail_routing(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    world.drains(&made[0]);
    for _ in 0..3 {
        world.passes();
        assert_eq!(world.tick(), None);
        assert_eq!(world.routed_to().as_ref(), Some(&made[0].id));
        assert!(world.is_told(&made[0]), "visitors arrive there still");
    }
    world.cloud.fail_routing(None);
    world.passes();
    world.passes();
    let gone = world.tick().expect("nobody arrives there any more");
    assert_eq!(gone.what, format!("destroyed {} in hetzner", made[0].id));
    assert_eq!(world.routed_to().as_ref(), Some(&made[1].id));
}

#[test]
fn a_server_the_address_is_on_its_way_to_is_told_where_the_apps_run() {
    let (world, made) = World::arriving_at_the_second();
    assert_eq!(world.tick(), None);
    world.cloud.end_move(true);
    assert_eq!(world.routed_to().as_ref(), Some(&made[1].id));
    assert!(world.is_told(&made[1]), "visitors arrive there now");
    world.passes();
    world.cloud.end_move(true);
    world.passes();
    assert!(world.tick().is_some() && world.tick().is_some(), "both go");
    let left: Vec<ServerId> =
        block_on(world.clouds.servers(&world.team)).unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(left, [made[2].id.clone()]);
}

#[test]
fn a_person_removes_a_server_only_once_the_address_has_left_it() {
    let (world, made) = World::on_the_edge(&[8192, 4096]);
    let refused = world.removes(&made[0]);
    assert!(is_in_the_edge(&refused), "{refused:?}");
    assert_eq!(world.standing(&made[0].id), Standing::Draining, "so that the edge hands its part on");
    world.cloud.fail_routing(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    world.passes();
    let refused = world.removes(&made[0]);
    assert!(is_in_the_edge(&refused) && world.is_told(&made[0]), "{refused:?}");
    world.cloud.fail_routing(None);
    world.passes();
    world.passes();
    world.removes(&made[0]).unwrap();
    assert_eq!((world.machines(), world.standing(&made[0].id)), (1, Standing::Retired));
}

#[test]
fn a_person_removes_no_server_the_address_is_on_its_way_to() {
    let (world, made) = World::arriving_at_the_second();
    let refused = world.removes(&made[1]);
    assert!(is_in_the_edge(&refused) && world.is_told(&made[1]), "{refused:?}");
    world.cloud.end_move(true);
    assert!(is_in_the_edge(&world.removes(&made[1])), "it arrived");
}

/// `leaving` asks for the edge afresh under its lock, however new the rows a look goes by are: what the pass read of the
/// edge is where the address was then.
#[test]
fn a_server_the_address_came_to_after_the_pass_read_is_kept() {
    for came in [false, true] {
        let (world, made) = World::on_the_edge(&[8192, 4096, 2048]);
        world.passes();
        world.drains(&made[2]);
        let rows = block_on(world.read_with_edges(from_ref(&world.team))).unwrap();
        if came {
            let (from, to) = (Standing::Draining, Standing::Active);
            assert!(block_on(world.servers.stand(&made[2].id, from, to, false)).unwrap());
            let edge = block_on(world.servers.edge(&world.team)).unwrap().unwrap();
            let chosen =
                world.servers.choose_edge(&world.team, edge.revision, Some(&made[2].id), Some(&made[0].id));
            assert!(matches!(block_on(chosen).unwrap(), EdgeWritten::Done(_)));
            world.drains(&made[2]);
        }
        let again = || async { panic!("the rows are new") };
        let looked =
            block_on(world.autoscaling().tick_on(&rows, again, |_| Some(&world.cloud), &test_release()))
                .unwrap();
        let said: Vec<_> = looked.wrote.into_iter().map(|entry| entry.what).collect();
        let destroyed = format!("destroyed {} in hetzner", made[2].id);
        let (expected, machines): (&[_], _) = if came { (&[], 3) } else { (&[destroyed], 2) };
        assert_eq!((said.as_slice(), world.machines()), (expected, machines), "came: {came}");
        assert_eq!(looked.failed, [""; 0], "came: {came}");
    }
}

/// The apps are what a person can do something about, so they are told of those and not of the edge.
#[test]
fn a_holder_that_runs_apps_is_kept_for_them_and_goes_back_to_work() {
    let (world, made) = World::on_the_edge(&[8192, 4096]);
    let placement = Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Production,
        server: made[0].id.clone(),
        memory_mb: 256,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placement)).unwrap();
    let refused = world.removes(&made[0]);
    assert_eq!(refused, Err(AutoscaleError::RunsApps { server: made[0].id.to_string(), apps: 1 }));
    assert_eq!(world.standing(&made[0].id), Standing::Active);
}

/// Left draining, it would wait for the address to leave it, and then be kept all the same.
#[test]
fn a_holder_a_service_is_on_is_kept_for_it_and_goes_back_to_work() {
    let (world, made) = World::on_the_edge(&[8192, 4096]);
    let services = marketplace(&world.servers);
    serves((&world.servers, &services), &made[0].id, "shop-db", world.clock.now());
    let refused = world.removes(&made[0]);
    assert!(matches!(refused, Err(AutoscaleError::HoldsServices(_))), "{refused:?}");
    assert_eq!(world.standing(&made[0].id), Standing::Active);
}

#[test]
fn an_empty_server_is_kept_while_the_cloud_does_not_say_where_the_address_is() {
    let (world, made) = World::on_the_edge(&[8192, 4096, 2048]);
    world.passes();
    world.drains(&made[2]);
    world.cloud.renew_token("another");
    let kept = world.tick().expect("it is said");
    assert!(kept.what.starts_with(&format!("kept {}, which runs no apps: ", made[2].id)), "{}", kept.what);
    assert_eq!((kept.done, world.standing(&made[2].id)), (false, Standing::Draining));
    assert_eq!(world.tick(), None, "once");
}

/// Nothing would ever say that it left: the record names every server it may have been routed to.
#[test]
fn a_person_removes_a_server_whose_edge_address_was_deleted_at_the_provider() {
    let (world, made) = World::on_the_edge(&[8192, 4096]);
    world.drains(&made[0]);
    world.passes();
    let edge = block_on(world.servers.edge(&world.team)).unwrap().unwrap();
    assert!(!edge.names(&made[0].id) && edge.may_be_routed_to(&made[0].id));
    block_on(world.cloud.delete_address("provider-token", &edge.address_id)).unwrap();
    world.removes(&made[0]).unwrap();
    assert_eq!(world.machines(), 1);
}
