use std::time::Duration;

use weft_adapter_fakes::{
    FakeCloud, ManualClock, MemoryActivity, MemoryClouds, MemoryServers, SequentialIds, TestSealer,
};
use weft_domain::{AgentReport, EnvTarget, Placement, ProjectId, Standing};
use weft_testkit::block_on;

use super::*;
use crate::server_install::test_release;

struct World {
    team: TeamId,
    servers: MemoryServers,
    clouds: MemoryClouds,
    activity: MemoryActivity,
    sealer: TestSealer,
    ids: SequentialIds,
    clock: ManualClock,
    cloud: FakeCloud,
}

impl World {
    /// A Hetzner account with a server Weft made there for each of `memory`, each called in with that much.
    fn new(memory: &[u64]) -> Self {
        let world = Self::empty(FakeCloud::for_token("provider-token"));
        for memory_mb in memory {
            world.add("fra1", *memory_mb);
        }
        world
    }

    /// A server Weft makes in `region`, which is the account's from then on, called in with `memory_mb`.
    fn add(&self, region: &str, memory_mb: u64) -> ServerId {
        let edge = self.edge();
        let clouds = edge.cloud();
        block_on(clouds.connect(&self.cloud, CloudKind::Hetzner, region, "5", "provider-token")).unwrap();
        let (made, _) =
            block_on(clouds.create_server(&self.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
        self.call_in(&made.id, memory_mb, true);
        made.id
    }

    fn empty(cloud: FakeCloud) -> Self {
        let world = Self {
            team: TeamId::first(),
            servers: MemoryServers::default(),
            clouds: MemoryClouds::default(),
            activity: MemoryActivity::default(),
            sealer: TestSealer::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(1_000_000),
            cloud,
        };
        let edge = world.edge();
        let clouds = edge.cloud();
        block_on(clouds.connect(&world.cloud, CloudKind::Hetzner, "fra1", "5", "provider-token")).unwrap();
        world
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

    fn call_in(&self, server: &ServerId, memory_mb: u64, edge_ready: bool) {
        let report = AgentReport { edge_ready, ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(self.servers.seen(server, &self.team, &report, self.clock.now())).unwrap();
    }

    /// Destroyed as `Clouds::destroy_server` is everywhere: under the edge's lock, where the edge lets it go.
    fn destroy(&self, server: &CloudServer) -> Result<(), CloudError> {
        let edge = self.edge();
        let clouds = edge.cloud();
        let destroy = clouds.destroy_server(&self.cloud, server);
        block_on(guarded(&self.servers, &self.cloud, "provider-token", server, destroy)).map(|_| ())
    }

    fn made(&self) -> Vec<CloudServer> {
        block_on(self.clouds.servers(&self.team)).unwrap()
    }

    fn id(&self, nth: usize) -> ServerId {
        self.made()[nth].id.clone()
    }

    /// The server Weft made whose machine the edge address is routed to.
    fn routed_to(&self) -> Option<ServerId> {
        let routed = self.cloud.addresses().first()?.routed_to.clone()?;
        self.made()
            .into_iter()
            .find(|m| m.machine.as_ref().is_some_and(|id| id.as_str() == routed))
            .map(|m| m.id)
    }

    fn enable(&self) -> Result<EdgeRecord, EdgeError> {
        block_on(self.edge().enable(&self.cloud, CloudKind::Hetzner))
    }

    /// Both halves of a look, as the loop takes them.
    fn pass(&self) -> Vec<Activity> {
        let mut told = block_on(self.edge().choose_servers()).unwrap();
        told.extend(block_on(self.edge().bring_provider(&self.cloud)).unwrap());
        told
    }

    fn pair(&self) -> (Option<ServerId>, Option<ServerId>) {
        let edge = block_on(self.edge().get()).unwrap().unwrap();
        (edge.holder, edge.standby)
    }
}

#[test]
fn turns_on_with_the_two_roomiest_servers_and_routes_the_address_to_the_first() {
    let world = World::new(&[2048, 8192, 4096]);
    let edge = world.enable().unwrap();
    assert_eq!((edge.holder.clone(), edge.standby.clone()), (Some(world.id(1)), Some(world.id(2))));
    assert_eq!((edge.address_id.as_str(), edge.revision, edge.since), ("ip-1", 1, world.clock.now()));
    assert_eq!(world.cloud.addresses().len(), 1);
    assert_eq!(world.routed_to(), Some(world.id(1)));
    let logged = block_on(world.activity.recent_by(&world.team, EDGE, 5)).unwrap();
    assert_eq!(logged.len(), 1);
    assert!(logged[0].what.starts_with(&format!("edge mode is on: every app answers at {}", edge.address)));
    assert_eq!(world.enable(), Err(EdgeError::AlreadyOn(edge.address)));
    assert_eq!(world.cloud.addresses().len(), 1, "no second address");
}

#[test]
fn refuses_to_turn_on_with_no_servers_that_may_hold_it() {
    let world = World::new(&[4096]);
    world.call_in(&world.id(0), 4096, false);
    assert_eq!(
        world.enable().unwrap_err().to_string(),
        format!(
            "edge mode needs at least one of your servers in hetzner that is online and takes production: none \
             are: {} cannot add the address to itself",
            world.id(0)
        )
    );
    assert!(world.cloud.addresses().is_empty(), "nothing was asked of the provider");
    let unconnected = block_on(world.edge().enable(&world.cloud, CloudKind::DigitalOcean));
    assert!(matches!(unconnected, Err(EdgeError::Clouds(CloudError::NotConnected(_)))), "{unconnected:?}");
}

#[test]
fn turns_on_with_one_server_and_automatically_assigns_standby_when_a_second_joins() {
    let world = World::new(&[4096]);
    let one = world.id(0);
    let edge = world.enable().unwrap();
    assert_eq!((edge.holder.clone(), edge.standby.clone()), (Some(one.clone()), None));
    assert_eq!(world.routed_to(), Some(one.clone()));
    let logged = block_on(world.activity.recent_by(&world.team, EDGE, 5)).unwrap();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].why, "nothing stands by yet");
    assert!(world.pass().is_empty(), "nothing changed while still one server");

    let (two, _) =
        block_on(world.edge().cloud().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .unwrap();
    world.call_in(&two.id, 8192, true);
    let told = world.pass();
    assert_eq!(world.pair(), (Some(one.clone()), Some(two.id.clone())));
    assert_eq!(world.routed_to(), Some(one), "holder kept while healthy");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].what, format!("{} stands by for the edge address {}", two.id, edge.address));
    assert_eq!(told[0].why, "nothing stood by");
    assert!(world.pass().is_empty(), "standby promotion said once");

    world.clock.advance(Duration::from_secs(120));
    world.call_in(&two.id, 8192, true);
    let failover = world.pass();
    assert_eq!(world.pair(), (Some(two.id.clone()), None));
    assert_eq!(world.routed_to(), Some(two.id.clone()));
    assert_eq!(failover.len(), 1);
    assert!(failover[0].what.contains(&format!("{} took the edge address", two.id)));
}

#[test]
fn a_pass_hands_the_address_to_the_standby_when_the_holder_goes_offline_and_says_so_once() {
    let world = World::new(&[8192, 4096, 2048]);
    world.enable().unwrap();
    let (one, two, three) = (world.id(0), world.id(1), world.id(2));
    assert!(world.pass().is_empty(), "nothing changed");
    world.clock.advance(Duration::from_secs(120));
    world.call_in(&two, 4096, true);
    world.call_in(&three, 2048, true);
    let told = world.pass();
    assert_eq!(world.pair(), (Some(two.clone()), Some(three.clone())));
    assert_eq!(world.routed_to(), Some(two.clone()), "routed to the new holder");
    assert_eq!(told.len(), 1);
    assert!(told[0].what.contains(&format!("{two} took the edge address")), "{}", told[0].what);
    assert!(told[0].what.ends_with(&format!("{one} went offline")), "{}", told[0].what);
    assert!(world.pass().is_empty(), "said once");
    world.call_in(&one, 8192, true);
    assert!(world.pass().is_empty(), "a holder that works is kept");
    assert_eq!(world.pair(), (Some(two), Some(three)));
}

#[test]
fn a_pass_routes_the_address_again_where_the_provider_lost_it() {
    let world = World::new(&[8192, 4096]);
    world.enable().unwrap();
    world.cloud.fail_routing(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    world.clock.advance(Duration::from_secs(120));
    world.call_in(&world.id(1), 4096, true);
    block_on(world.edge().choose_servers()).unwrap();
    assert!(block_on(world.edge().bring_provider(&world.cloud)).is_err());
    assert_eq!(world.routed_to(), Some(world.id(0)), "the provider could not be reached to move it");
    world.cloud.fail_routing(None);
    world.pass();
    assert_eq!(world.routed_to(), Some(world.id(1)));
}

#[test]
fn turning_off_points_names_back_and_gives_the_address_back_two_ttls_later() {
    let world = World::new(&[8192, 4096]);
    let address = world.enable().unwrap().address;
    let ended = block_on(world.edge().disable()).unwrap();
    assert_eq!(ended.ending, Some(world.clock.now()));
    let at = ended.given_back_at().unwrap();
    assert_eq!(world.enable(), Err(EdgeError::TurningOff { address, when: format!("at {}", at.iso8601()) }));
    assert_eq!(block_on(world.edge().disable()).unwrap(), ended, "turned off already");
    world.clock.advance(Duration::from_secs(119));
    world.pass();
    assert_eq!(world.cloud.addresses().len(), 1, "resolvers may still hold it");
    world.clock.advance(Duration::from_secs(1));
    world.pass();
    assert!(world.cloud.addresses().is_empty(), "given back");
    assert_eq!(block_on(world.edge().get()).unwrap(), None);
    assert_eq!(block_on(world.edge().disable()), Err(EdgeError::Off));
    world.call_in(&world.id(0), 8192, true);
    world.call_in(&world.id(1), 4096, true);
    world.enable().unwrap();
}

/// The publisher out of reach (its token ran out, say): the names stay at the address, which was given back all the same
/// two minutes later, for the provider's next customer to answer for them.
#[test]
fn an_address_weft_still_publishes_is_not_given_back() {
    let world = World::new(&[8192, 4096]);
    let edge = || Edge { published: true, ..world.edge() };
    let address = world.enable().unwrap();
    let ended = block_on(edge().disable()).unwrap();
    assert_eq!((ended.names_left, ended.given_back_at()), (None, None));
    let again = world.enable().unwrap_err().to_string();
    assert!(
        again.contains("is given back two minutes after the last of Weft's names has left it"),
        "{again}"
    );
    let look = |seconds| {
        world.clock.advance(Duration::from_secs(seconds));
        block_on(edge().bring_provider(&world.cloud)).unwrap();
        world.cloud.addresses().len()
    };
    assert_eq!(look(3_600), 1, "the names are at it still");
    let left = world.servers.edge_names_left(&world.team, &address.address_id, world.clock.now());
    assert!(block_on(left).unwrap());
    assert_eq!(look(119), 1, "resolvers may still hold it");
    assert_eq!(look(1), 0, "given back, and billed no more");
}

#[test]
fn a_server_the_edge_names_is_not_destroyed_until_a_pass_hands_it_on() {
    let world = World::new(&[8192, 4096, 2048]);
    world.enable().unwrap();
    let holder = world.made().into_iter().next().unwrap();
    assert!(block_on(world.servers.stand(&holder.id, Standing::Active, Standing::Draining, false)).unwrap());
    let refused = world.destroy(&holder);
    assert!(matches!(refused, Err(CloudError::InEdge { .. })), "{refused:?}");
    let said = refused.unwrap_err().to_string();
    assert!(said.ends_with(&format!("and {} can be destroyed then", holder.id)), "{said}");
    assert_eq!(world.made().len(), 3, "still there");
    world.pass();
    assert_eq!(world.pair(), (Some(world.id(1)), Some(world.id(2))));
    world.destroy(&holder).unwrap();
    assert_eq!(world.made().len(), 2);
}

/// It was refused for ever: with no server left to route the address to, it stayed routed to the retired one, which its
/// provider went on billing.
#[test]
fn the_last_server_of_an_edge_is_destroyed_once_no_other_can_take_the_address() {
    let world = World::new(&[8192]);
    world.enable().unwrap();
    let last = world.made().remove(0);
    assert!(block_on(world.servers.stand(&last.id, Standing::Active, Standing::Draining, false)).unwrap());
    let refused = world.destroy(&last).unwrap_err().to_string();
    assert!(refused.contains("takes it off this server"), "{refused}");
    world.pass();
    assert_eq!((world.pair(), world.routed_to()), ((None, None), Some(last.id.clone())));
    world.destroy(&last).unwrap();
    assert!(world.made().is_empty(), "{} is billed no more", last.id);
    assert_eq!(world.cloud.addresses()[0].routed_to, None);
    let next = world.add("fra1", 4096);
    world.pass();
    assert_eq!((world.pair(), world.routed_to()), ((Some(next.clone()), None), Some(next)));
}

#[test]
fn a_server_still_carrying_an_address_turned_off_is_destroyed_once_it_is_given_back() {
    let world = World::new(&[8192, 4096]);
    world.enable().unwrap();
    let at = block_on(world.edge().disable()).unwrap().given_back_when().unwrap();
    let holder = world.made().remove(0);
    let refused = world.destroy(&holder).unwrap_err().to_string();
    assert!(refused.contains(&format!("edge mode is off and it is given back {at}, and")), "{refused}");
    world.clock.advance(Duration::from_secs(120));
    world.pass();
    world.destroy(&holder).unwrap();
}

#[test]
fn an_account_holding_the_edge_address_is_not_disconnected_until_it_is_given_back() {
    let world = World::new(&[8192, 4096]);
    let address = world.enable().unwrap().address;
    // Its servers gone, as when their machines were removed at the provider and then from Weft.
    for made in world.made() {
        assert!(block_on(world.clouds.forget(&world.team, &made.id)).unwrap());
    }
    let disconnect = || block_on(world.edge().disconnect(&world.cloud, CloudKind::Hetzner));
    assert_eq!(disconnect(), Err(CloudError::HoldsEdge { kind: "hetzner", address, until: None }));
    assert_eq!(
        disconnect().unwrap_err().to_string(),
        format!(
            "hetzner holds the edge address {address}, which only its token gives back: turn edge mode off with \
             `weft edge disable` first, and disconnect it once the address is given back, two minutes later"
        )
    );
    let at = block_on(world.edge().disable()).unwrap().given_back_at().unwrap().iso8601();
    let refused = disconnect().unwrap_err().to_string();
    assert!(
        refused.ends_with(&format!("it is given back at {at}, and the account can be disconnected then")),
        "{refused}"
    );
    world.clock.advance(Duration::from_secs(120));
    world.pass();
    assert!(world.cloud.addresses().is_empty(), "given back with the account's token");
    disconnect().unwrap();
    let other = block_on(world.edge().disconnect(&world.cloud, CloudKind::DigitalOcean));
    assert!(matches!(other, Err(CloudError::NotConnected(_))), "{other:?}");
}

#[test]
fn sorts_servers_by_room_after_what_their_apps_set_aside() {
    let world = World::new(&[8192, 4096, 4096]);
    let placement = Placement {
        project: ProjectId::parse("prj_big").unwrap(),
        environment: EnvTarget::Production,
        server: world.id(0),
        memory_mb: 6144,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placement)).unwrap();
    let sorted = block_on(world.edge().sorted(CloudKind::Hetzner, Some("fra1"), None)).unwrap();
    assert_eq!(sorted.fit, [world.id(1), world.id(2), world.id(0)]);
    assert!(sorted.unfit.is_empty());
}

#[path = "edge_asked_tests.rs"]
mod asked;

#[path = "cloud_tokens_tests.rs"]
mod cloud_tokens;

#[path = "edge_routing_tests.rs"]
mod routing;

#[path = "edge_told_tests.rs"]
mod told;
