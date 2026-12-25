//! A team's names while its edge mode is on (decision 0086), as no server can hold the address, and once it is turned off.

use weft_ports::{EdgeStore, EdgeWritten};

use super::*;

/// A team's edge on its two servers: `srv_a` holding 95.217.0.50, `srv_b` standing by.
pub(super) fn edge_on(servers: &MemoryServers) -> weft_domain::EdgeRecord {
    let record = weft_domain::EdgeRecord {
        team: TeamId::parse("team_a").unwrap(),
        cloud: weft_domain::CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: "95.217.0.50".parse().unwrap(),
        region: None,
        holder: Some(ServerId::parse("srv_a").unwrap()),
        standby: Some(ServerId::parse("srv_b").unwrap()),
        routes: Default::default(),
        revision: 0,
        since: NOW,
        ending: None,
        names_left: None,
        read_at: None,
    };
    let EdgeWritten::Done(started) = block_on(servers.start_edge(&record)).unwrap() else {
        panic!("not started")
    };
    *started
}

#[test]
fn points_every_name_of_a_team_with_edge_mode_on_at_its_edge_address_until_it_is_turned_off() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "feature/login"]);
    world.project("prj_blog", "team_b", "blog", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.server("srv_c", "team_b", Some("95.217.0.3"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let started = edge_on(&world.servers);
    let edge = ["95.217.0.50"];
    let theirs = ["95.217.0.3"];
    assert_eq!(
        world.wanted(false),
        [
            entry(&prod("prj_blog", "blog"), &theirs),
            entry(&prev("prj_shop", "feature/login", "shop"), &edge),
            entry(&prev("prj_blog", "main", "blog"), &theirs),
            entry(&prev("prj_shop", "main", "shop"), &edge),
            entry(&prod("prj_shop", "shop"), &edge),
        ],
        "another team's names are its own"
    );
    block_on(world.servers.end_edge(&started.team, started.revision, NOW)).unwrap();
    let wanted = world.wanted(false);
    assert!(wanted.contains(&entry(&prod("prj_shop", "shop"), &["95.217.0.2"])), "{wanted:?}");
}

#[test]
fn points_names_back_at_their_servers_while_no_server_can_hold_the_edge_address() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let started = edge_on(&world.servers);
    block_on(world.servers.choose_edge(&started.team, started.revision, None, None)).unwrap();
    let shop_host = prod("prj_shop", "shop");
    let wanted = world.wanted(false);
    assert!(wanted.contains(&entry(&shop_host, &["95.217.0.2"])), "routed nowhere: {wanted:?}");
    let back = block_on(world.servers.edge(&started.team)).unwrap().unwrap();
    let a = ServerId::parse("srv_a").unwrap();
    block_on(world.servers.choose_edge(&back.team, back.revision, Some(&a), None)).unwrap();
    assert!(world.wanted(false).contains(&entry(&shop_host, &["95.217.0.50"])), "held again");
}

#[test]
fn records_that_the_names_left_an_edge_turned_off_once_a_pass_that_read_it_so_finished() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let started = edge_on(&world.servers);
    let pass = |seconds: u64| {
        let now = Timestamp::from_millis(NOW.as_millis() + seconds * 1_000);
        let done = block_on(world.names(false).reconcile(now));
        let left = block_on(world.servers.edge(&started.team)).unwrap().unwrap().names_left;
        (done.is_ok(), left.map(|at| (at.as_millis() - NOW.as_millis()) / 1_000))
    };
    assert_eq!(pass(0), (true, None), "every name is at the address");
    block_on(world.servers.end_edge(&started.team, started.revision, NOW)).unwrap();
    world.dns.fail(true);
    assert_eq!(pass(30), (false, None), "and stays there while the publisher cannot be reached");
    world.dns.fail(false);
    assert_eq!(pass(60), (true, Some(60)));
    assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")), ["95.217.0.2".parse::<IpAddr>().unwrap()]);
    assert_eq!(pass(90), (true, Some(60)), "the first time is kept");
}

/// The last server that carried the address is destroyed by this: it answers there for whoever is led there still.
#[test]
fn records_that_the_names_left_an_edge_no_server_holds_once_a_pass_that_read_it_so_finished() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let started = edge_on(&world.servers);
    let pass = |seconds: u64| {
        let now = Timestamp::from_millis(NOW.as_millis() + seconds * 1_000);
        let done = block_on(world.names(false).reconcile(now));
        let left = block_on(world.servers.edge(&started.team)).unwrap().unwrap().names_left;
        (done.is_ok(), left.map(|at| (at.as_millis() - NOW.as_millis()) / 1_000))
    };
    assert_eq!(pass(0), (true, None), "every name is at the address");
    block_on(world.servers.choose_edge(&started.team, started.revision, None, None)).unwrap();
    world.dns.fail(true);
    assert_eq!(pass(30), (false, None), "and stays there while the publisher cannot be reached");
    world.dns.fail(false);
    assert_eq!(pass(60), (true, Some(60)));
    assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")), ["95.217.0.2".parse::<IpAddr>().unwrap()]);
    let a = ServerId::parse("srv_a").unwrap();
    block_on(world.servers.choose_edge(&started.team, 2, Some(&a), None)).unwrap();
    assert_eq!(pass(90), (true, None), "a server took the address, and the names are there again");
}
