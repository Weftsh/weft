//! A team's names while its edge mode is on (decision 0086), as no server can hold the address, and once it is turned off.

use weft_ports::{EdgeStore, EdgeWritten};

use super::moves::after;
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

const EDGE: &str = "95.217.0.50";

/// shop of team_a on its srv_b at 95.217.0.2, with both its names at the team's edge address.
fn shop_at_its_edge() -> (World, weft_domain::EdgeRecord) {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_b");
    let edge = edge_on(&world.servers);
    world.pass(NOW);
    for name in [prod("prj_shop", "shop"), prev("prj_shop", "main", "shop")] {
        assert_eq!(leads(&world, &name), [EDGE]);
    }
    (world, edge)
}

impl World {
    fn turn_off(&self, edge: &weft_domain::EdgeRecord) {
        let ended = block_on(self.servers.end_edge(&edge.team, edge.revision, NOW)).unwrap();
        assert!(matches!(ended, EdgeWritten::Done(_)), "{ended:?}");
    }

    fn held_by_none(&self, edge: &weft_domain::EdgeRecord) {
        let none = block_on(self.servers.choose_edge(&edge.team, edge.revision, None, None)).unwrap();
        assert!(matches!(none, EdgeWritten::Done(_)), "{none:?}");
    }

    fn names_left(&self, team: &TeamId) -> Option<Timestamp> {
        block_on(self.servers.edge(team)).unwrap().unwrap().names_left
    }
}

/// Where the provider says `name` leads.
fn leads(world: &World, name: &str) -> Vec<String> {
    world.dns.addresses(name).iter().map(ToString::to_string).collect()
}

fn addresses_of(all: &[&str]) -> BTreeSet<IpAddr> {
    all.iter().map(|address| address.parse().unwrap()).collect()
}

/// A way that names come to belong at an edge's address no more.
type Leaves = fn(&World, &weft_domain::EdgeRecord);

/// How many names `pass` kept each team's edge for.
fn kept_for(pass: &Pass) -> Vec<(&str, usize)> {
    pass.edges_kept.iter().map(|(team, kept)| (team.as_str(), kept.names)).collect()
}

/// The model's `must-fail-refused`: the address would go to another customer, or its last server be destroyed, with
/// production's name on it. Both ways that names leave an address: it is turned off, or no server holds it.
#[test]
fn an_edge_is_not_recorded_as_left_while_the_dns_refuses_to_take_a_name_away_from_its_address() {
    for (way, leave) in
        [("turned off", World::turn_off as Leaves), ("held by no server", World::held_by_none)]
    {
        let (world, edge) = shop_at_its_edge();
        let (production, preview) = (prod("prj_shop", "shop"), prev("prj_shop", "main", "shop"));
        world.dns.refuse(&production);
        leave(&world, &edge);
        for seconds in [30, 60] {
            let pass = world.pass(after(seconds));
            assert_eq!(leads(&world, &production), [EDGE], "{way}");
            assert_eq!(leads(&world, &preview), ["95.217.0.2"], "{way}: every other name is at its server");
            assert_eq!(world.names_left(&edge.team), None, "{way}, after {seconds} seconds");
            assert_eq!(kept_for(&pass), [("team_a", 1)], "{way}");
        }
        world.dns.accept(&production);
        let pass = world.pass(after(90));
        assert_eq!(leads(&world, &production), ["95.217.0.2"], "{way}");
        assert_eq!(world.names_left(&edge.team), Some(after(90)), "{way}");
        assert_eq!(kept_for(&pass), [], "{way}");
    }
}

#[test]
fn a_name_a_change_cut_off_half_way_left_at_the_edge_address_and_its_server_counts_as_at_the_address() {
    let (world, edge) = shop_at_its_edge();
    let production = prod("prj_shop", "shop");
    block_on(world.dns.publish(&production, &addresses_of(&[EDGE, "95.217.0.2"]))).unwrap();
    world.dns.refuse(&production);
    world.turn_off(&edge);
    assert_eq!(kept_for(&world.pass(after(30))), [("team_a", 1)]);
    assert_eq!(world.names_left(&edge.team), None);
    world.dns.accept(&production);
    world.pass(after(60));
    assert_eq!(leads(&world, &production), ["95.217.0.2"]);
    assert_eq!(world.names_left(&edge.team), Some(after(60)));
}

#[test]
fn a_name_nobody_wants_any_more_counts_while_the_dns_refuses_to_remove_it_from_the_edge_address() {
    let (mut world, edge) = shop_at_its_edge();
    let names = [prod("prj_shop", "shop"), prev("prj_shop", "main", "shop")];
    names.iter().for_each(|name| world.dns.refuse(name));
    world.projects = MemoryProjects::default();
    world.turn_off(&edge);
    assert_eq!(kept_for(&world.pass(after(30))), [("team_a", 2)]);
    world.dns.accept(&names[0]);
    assert_eq!(kept_for(&world.pass(after(60))), [("team_a", 1)]);
    assert_eq!(world.names_left(&edge.team), None);
    world.dns.accept(&names[1]);
    world.pass(after(90));
    assert_eq!((leads(&world, &names[0]), leads(&world, &names[1])), (vec![], vec![]));
    assert_eq!(world.names_left(&edge.team), Some(after(90)));
}

/// Its owner's own record is at the provider, which no listing of Weft's names has.
#[test]
fn a_refused_name_that_weft_has_nothing_published_for_keeps_no_edge() {
    let (world, edge) = shop_at_its_edge();
    let production = prod("prj_shop", "shop");
    block_on(world.dns.publish(&production, &BTreeSet::new())).unwrap();
    world.dns.refuse(&production);
    world.turn_off(&edge);
    let pass = world.pass(after(30));
    assert_eq!((pass.refused.len(), kept_for(&pass)), (1, vec![]));
    assert_eq!(world.names_left(&edge.team), Some(after(30)));
}

#[test]
fn a_refused_name_listed_at_another_address_only_keeps_no_edge() {
    let (world, edge) = shop_at_its_edge();
    let production = prod("prj_shop", "shop");
    block_on(world.dns.publish(&production, &addresses_of(&["95.217.0.9"]))).unwrap();
    world.dns.refuse(&production);
    world.turn_off(&edge);
    let pass = world.pass(after(30));
    assert_eq!((pass.refused.len(), kept_for(&pass)), (1, vec![]));
    assert_eq!(leads(&world, &production), ["95.217.0.9"]);
    assert_eq!(world.names_left(&edge.team), Some(after(30)));
}

/// Whosever name it is: one of team_a's that leads to team_b's address keeps that one, and not its own team's.
#[test]
fn a_refused_name_at_another_teams_edge_address_keeps_that_teams_edge_alone() {
    let (world, ours) = shop_at_its_edge();
    world.server("srv_c", "team_b", Some("95.217.0.3"), 0);
    let theirs = weft_domain::EdgeRecord {
        team: TeamId::parse("team_b").unwrap(),
        address_id: "ip-2".into(),
        address: "95.217.0.60".parse().unwrap(),
        holder: Some(ServerId::parse("srv_c").unwrap()),
        standby: None,
        ..ours.clone()
    };
    let EdgeWritten::Done(theirs) = block_on(world.servers.start_edge(&theirs)).unwrap() else {
        panic!("not started")
    };
    let production = prod("prj_shop", "shop");
    block_on(world.dns.publish(&production, &addresses_of(&["95.217.0.60"]))).unwrap();
    world.dns.refuse(&production);
    world.turn_off(&ours);
    world.turn_off(&theirs);
    assert_eq!(kept_for(&world.pass(after(30))), [("team_b", 1)]);
    assert_eq!((world.names_left(&ours.team), world.names_left(&theirs.team)), (Some(after(30)), None));
}
