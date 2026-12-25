//! An edge address whose provider does not route it where Weft asks (decision 0086): every name of the team pointed at an
//! address that led nowhere, the address was billed for nothing, and Weft said that edge mode was on.

use weft_domain::{ALERT_LEASE, EmailAddress};
use weft_ports::AlertStore;

use super::*;

impl World {
    /// A Hetzner account with two regions, and servers of Weft's in both.
    fn in_two_regions(servers: &[(&str, u64)]) -> Self {
        let size = CloudKind::Hetzner.size();
        let world = Self::empty(FakeCloud::for_token("provider-token").offering(size, &["fra1", "ash"]));
        for (region, memory_mb) in servers {
            world.add(region, *memory_mb);
        }
        world
    }

    pub(super) fn alerts(&self) -> Vec<String> {
        let claimed = block_on(self.activity.claim_alerts(self.clock.now(), ALERT_LEASE, 10)).unwrap();
        claimed.into_iter().map(|alert| alert.entry.what).collect()
    }

    pub(super) fn confirm_an_address(&self) {
        let address = EmailAddress::parse("ops@example.com").unwrap();
        let (now, until) = (self.clock.now(), self.clock.now().plus(Duration::from_secs(60)));
        block_on(self.activity.add_address(&self.team, &address, "digest", now, until)).unwrap();
        assert!(block_on(self.activity.confirm("digest", now)).unwrap().is_some());
    }
}

/// A token without `reserved_ip:update`, say, which made the address and then could not route it.
#[test]
fn edge_mode_stays_off_where_the_provider_does_not_route_the_address() {
    let world = World::new(&[8192, 4096]);
    for error in [
        ProviderError::Refused("you are not authorized to perform this operation".to_owned()),
        ProviderError::Rejected("the address is locked".to_owned()),
        ProviderError::NotFound("1001".to_owned()),
        ProviderError::Unavailable("the request timed out".to_owned()),
    ] {
        world.cloud.fail_routing(Some(error.clone()));
        assert_eq!(world.enable(), Err(EdgeError::Provider { kind: "hetzner", error }));
        assert_eq!(block_on(world.edge().get()).unwrap(), None, "no name points at the address");
        assert!(world.cloud.addresses().is_empty(), "nor is it billed");
    }
    assert!(block_on(world.activity.recent_by(&world.team, EDGE, 5)).unwrap().is_empty());
    world.cloud.fail_routing(None);
    world.enable().unwrap();
    assert_eq!(world.routed_to(), Some(world.id(0)));
}

#[test]
fn a_server_in_another_region_neither_holds_the_address_nor_stands_by_for_it() {
    // The roomiest is far away; the account makes its servers, and so the address, in fra1.
    let world = World::in_two_regions(&[("ash", 8192), ("fra1", 4096)]);
    let (far, near) = (world.id(0), world.id(1));
    let edge = world.enable().unwrap();
    assert_eq!((edge.region.as_deref(), edge.holder, edge.standby), (Some("fra1"), Some(near.clone()), None));
    assert_eq!(world.routed_to(), Some(near.clone()));
    // The account moves on; the address does not.
    let other = world.add("ash", 8192);
    assert!(world.pass().is_empty(), "{other} does not stand by either");
    world.clock.advance(Duration::from_secs(120));
    for server in [&far, &other] {
        world.call_in(server, 8192, true);
    }
    let told = world.pass();
    assert_eq!(world.pair(), (None, None), "each name points at its own server, rather than at nothing");
    assert!(told[0].what.ends_with(&format!("{near} went offline")), "{}", told[0].what);
}

#[test]
fn says_that_the_servers_that_would_do_are_in_another_region() {
    let world = World::in_two_regions(&[("ash", 8192)]);
    let edge = world.edge();
    let clouds = edge.cloud();
    block_on(clouds.connect(&world.cloud, CloudKind::Hetzner, "fra1", "5", "provider-token")).unwrap();
    let said = world.enable().unwrap_err().to_string();
    let why = format!("{} is in another region, where the provider does not route the address", world.id(0));
    assert!(said.ends_with(&why), "{said}");
    assert!(world.cloud.addresses().is_empty());
}

/// Turned on before Weft kept the region: the address is where the server is that it was routed to.
#[test]
fn an_edge_from_before_the_region_was_kept_moves_only_within_its_holders() {
    let world = World::in_two_regions(&[("fra1", 8192), ("ash", 8192), ("fra1", 1024)]);
    let (holder, far, near) = (world.id(0), world.id(1), world.id(2));
    let address = block_on(world.cloud.create_address("provider-token", "fra1", "weft-edge")).unwrap();
    let record = EdgeRecord {
        team: world.team.clone(),
        cloud: CloudKind::Hetzner,
        address_id: address.id,
        address: address.address,
        region: None,
        holder: Some(holder.clone()),
        standby: Some(far),
        routes: Default::default(),
        revision: 0,
        since: world.clock.now(),
        ending: None,
        names_left: None,
        read_at: None,
    };
    assert!(matches!(block_on(world.servers.start_edge(&record)), Ok(EdgeWritten::Done(_))));
    world.pass();
    assert_eq!(world.pair(), (Some(holder.clone()), Some(near)));
    assert_eq!(world.routed_to(), Some(holder));
}

/// Nothing said where the address is once the server that held it was gone: the next to call in took it, wherever it
/// was, and every name of the team pointed at an address that led nowhere.
#[test]
fn an_edge_from_before_the_region_was_kept_keeps_it_once_its_holder_is_gone() {
    let world = World::in_two_regions(&[("fra1", 8192)]);
    let holder = world.made().remove(0);
    let machine = holder.machine.clone().unwrap();
    let address = block_on(world.cloud.create_address("provider-token", "fra1", "weft-edge")).unwrap();
    block_on(world.cloud.route_address("provider-token", &address.id, machine.as_str())).unwrap();
    let record = EdgeRecord {
        team: world.team.clone(),
        cloud: CloudKind::Hetzner,
        address_id: address.id,
        address: address.address,
        region: None,
        holder: Some(holder.id.clone()),
        standby: None,
        routes: Default::default(),
        revision: 0,
        since: world.clock.now(),
        ending: None,
        names_left: None,
        read_at: None,
    };
    assert!(matches!(block_on(world.servers.start_edge(&record)), Ok(EdgeWritten::Done(_))));
    // The first look at it since finds that its holder went offline, and no other server.
    world.clock.advance(Duration::from_secs(120));
    world.pass();
    assert_eq!(world.pair(), (None, None));
    assert_eq!(block_on(world.edge().get()).unwrap().unwrap().region.as_deref(), Some("fra1"));
    world.pass();
    world.clock.advance(Duration::from_secs(120));
    world.destroy(&holder).unwrap();
    let far = world.add("ash", 8192);
    world.pass();
    assert_eq!(world.pair(), (None, None), "{far} is where the provider does not route the address");
    let near = world.add("fra1", 1024);
    world.pass();
    assert_eq!((world.pair(), world.routed_to()), ((Some(near.clone()), None), Some(near)));
}

#[test]
fn says_once_that_a_provider_no_longer_routes_the_address_and_mails_it() {
    let world = World::new(&[8192, 4096]);
    world.confirm_an_address();
    let address = world.enable().unwrap().address;
    let refuse = |words: &str| world.cloud.fail_routing(Some(ProviderError::Refused(words.to_owned())));
    refuse("no reserved_ip:update, request 1");
    world.clock.advance(Duration::from_secs(120));
    let two = world.id(1);
    world.call_in(&two, 4096, true);
    let told = world.pass();
    assert_eq!(told.len(), 2, "who took it, and that it leads nowhere: {told:?}");
    assert_eq!(told[1].what, format!("hetzner refuses to route the edge address {address} to {two}"));
    assert!(told[1].why.contains("no reserved_ip:update") && !told[1].done, "{}", told[1].why);
    assert_eq!(world.alerts(), [told[1].what.clone()]);
    refuse("no reserved_ip:update, request 2");
    assert_eq!((world.pass(), world.alerts()), (vec![], vec![]), "said once");
    world.cloud.fail_routing(None);
    world.pass();
    assert_eq!(world.routed_to(), Some(two));
}
