//! Which servers may hold a team's edge address, which a pass chooses (the model's `Eligible` and `Chosen`), and
//! what the activity log says of it.

use std::collections::BTreeSet;

use super::*;
use crate::machine_id::MachineId;
use crate::placement::ServerLabel;

const NOW: u64 = 1_000_000;

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

fn server(name: &str) -> ServerRecord {
    ServerRecord {
        id: id(name),
        team: TeamId::first(),
        agent_version: "0.1.0".into(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(NOW - 5_000),
        memory_mb: Some(4096),
        cpus: None,
        address: None,
        standing: Standing::Active,
        labels: ServerLabel::every(),
        updates_itself: false,
        router_down: false,
        edge_ready: true,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads: false,
        router_key: None,
        held: Default::default(),
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

fn record(holder: Option<&str>, standby: Option<&str>) -> EdgeRecord {
    EdgeRecord {
        team: TeamId::first(),
        cloud: CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: "203.0.113.50".parse().unwrap(),
        region: Some("fsn1".into()),
        holder: holder.map(id),
        standby: standby.map(id),
        routes: Default::default(),
        revision: 1,
        since: Timestamp::from_millis(0),
        ending: None,
        names_left: None,
    }
}

fn fit(server: &ServerRecord, in_account: bool, cloud: CloudKind) -> Result<(), Unfit> {
    fitness(server, in_account.then_some("fsn1"), cloud, Some("fsn1"), Timestamp::from_millis(NOW))
}

#[test]
fn a_server_holds_the_address_while_it_is_active_takes_production_and_answers() {
    let good = server("srv_1");
    assert_eq!(fit(&good, true, CloudKind::Hetzner), Ok(()));
    assert_eq!(fit(&good, false, CloudKind::Hetzner), Err(Unfit::Elsewhere));
    let draining = ServerRecord { standing: Standing::Draining, ..good.clone() };
    assert_eq!(fit(&draining, true, CloudKind::Hetzner), Err(Unfit::Leaving));
    let retired = ServerRecord { standing: Standing::Retired, ..good.clone() };
    assert_eq!(fit(&retired, true, CloudKind::Hetzner), Err(Unfit::Leaving));
    let previews = ServerRecord { labels: ServerLabel::parse_set("preview,build").unwrap(), ..good.clone() };
    assert_eq!(fit(&previews, true, CloudKind::Hetzner), Err(Unfit::NotProduction));
    let quiet = ServerRecord { last_seen: Timestamp::from_millis(NOW - 60_000), ..good.clone() };
    assert_eq!(fit(&quiet, true, CloudKind::Hetzner), Err(Unfit::Offline));
    let routerless = ServerRecord { router_down: true, ..good };
    assert_eq!(fit(&routerless, true, CloudKind::Hetzner), Err(Unfit::RouterDown));
}

/// The provider refuses to route it there, whatever Weft records: the address stayed on a server that had stopped, or on
/// none, with every name of the team pointing at it.
#[test]
fn a_server_holds_only_an_address_its_provider_routes_to_its_region() {
    let good = server("srv_1");
    let hold =
        |cloud, address, server| fitness(&good, Some(server), cloud, address, Timestamp::from_millis(NOW));
    for (cloud, address, server) in [
        (CloudKind::Hetzner, "fsn1", "fsn1"),
        (CloudKind::Hetzner, "fsn1", "hel1"),
        (CloudKind::Hetzner, "NBG1", "fsn1"),
        (CloudKind::Hetzner, "ash", "ash"),
        (CloudKind::DigitalOcean, "fra1", "fra1"),
        (CloudKind::Vultr, "ams", "AMS"),
    ] {
        assert_eq!(hold(cloud, Some(address), server), Ok(()), "{cloud:?} {address} {server}");
    }
    for (cloud, address, server) in [
        (CloudKind::Hetzner, "fsn1", "ash"),
        (CloudKind::Hetzner, "ash", "hil"),
        (CloudKind::DigitalOcean, "nyc1", "nyc3"),
        (CloudKind::Vultr, "ams", "fra"),
        // Hetzner's names say nothing of another provider's.
        (CloudKind::Vultr, "fsn1", "hel1"),
    ] {
        assert_eq!(
            hold(cloud, Some(address), server),
            Err(Unfit::AnotherRegion),
            "{cloud:?} {address} {server}"
        );
    }
    assert_eq!(hold(CloudKind::Vultr, None, "fra"), Ok(()), "an address whose region was not kept");
}

fn made_in(name: &str, region: &str) -> CloudServer {
    let (id, team, kind) = (id(name), TeamId::first(), CloudKind::Hetzner);
    CloudServer {
        id,
        team,
        kind,
        machine: Some(MachineId::parse("1").unwrap()),
        region: region.into(),
        created_at: Timestamp::from_millis(0),
        size: None,
        price: None,
    }
}

#[test]
fn a_server_that_cannot_add_the_address_holds_one_only_where_the_provider_needs_none() {
    let unready = ServerRecord { edge_ready: false, ..server("srv_1") };
    assert_eq!(fit(&unready, true, CloudKind::Hetzner), Err(Unfit::NoInterface));
    assert_eq!(fit(&unready, true, CloudKind::Vultr), Err(Unfit::NoInterface));
    assert_eq!(fit(&unready, true, CloudKind::DigitalOcean), Ok(()));
}

/// The model's `May`, held for every reason a server cannot hold the address: only those that pass by themselves, its
/// agent out of reach, its router down and the cloud not having said which machine it is, take no part away.
#[test]
fn a_server_has_a_part_in_the_edge_while_it_may_hold_the_address_or_the_edge_names_it() {
    let quiet = |server| ServerRecord { last_seen: Timestamp::from_millis(0), ..server };
    let servers = [
        server("srv_holder"),
        ServerRecord { standing: Standing::Draining, ..server("srv_standby") },
        server("srv_fit"),
        quiet(server("srv_offline")),
        ServerRecord { router_down: true, ..server("srv_routerless") },
        server("srv_unsaid"),
        ServerRecord { standing: Standing::Draining, ..server("srv_draining") },
        ServerRecord { standing: Standing::Retired, ..server("srv_retired") },
        ServerRecord { labels: [ServerLabel::parse("preview").unwrap()].into(), ..server("srv_previews") },
        ServerRecord { edge_ready: false, ..server("srv_unready") },
        server("srv_ssh"),
        server("srv_ash"),
        server("srv_vultr"),
    ];
    let in_ash = ["srv_ash"].map(|name| made_in(name, "ash"));
    let unsaid = CloudServer { machine: None, ..made_in("srv_unsaid", "fsn1") };
    let vultr = CloudServer { kind: CloudKind::Vultr, ..made_in("srv_vultr", "fsn1") };
    let elsewhere = ["srv_ssh", "srv_ash", "srv_vultr", "srv_unsaid"].map(id);
    let here = servers.iter().filter(|s| !elsewhere.contains(&s.id));
    let made: Vec<CloudServer> =
        here.map(|s| made_in(s.id.as_str(), "nbg1")).chain(in_ash).chain([unsaid, vultr]).collect();
    let having = |edge: &EdgeRecord| {
        let having = with_a_part(edge, &servers, &made).into_iter();
        having.map(|id| id.to_string()).collect::<Vec<_>>()
    };
    let edge = record(Some("srv_holder"), Some("srv_standby"));
    let may = ["srv_fit", "srv_holder", "srv_offline", "srv_routerless"];
    assert_eq!(having(&edge), [&may[..], &["srv_standby", "srv_unsaid"]].concat());
    let unnamed = record(None, None);
    assert_eq!(
        having(&unnamed),
        [&may[..], &["srv_unsaid"]].concat(),
        "the standby drains, and is named no more"
    );
    let routes = ["srv_holder", "srv_draining", "srv_previews", "srv_ssh"].map(id).into();
    let mut routed = [&may[..], &["srv_draining", "srv_previews", "srv_unsaid"]].concat();
    routed.sort_unstable();
    assert_eq!(
        having(&EdgeRecord { routes, ..unnamed }),
        routed,
        "visitors arrive where the address is, whatever became of the server, while it has a machine"
    );
    let long_ago = EdgeRecord { region: None, ..edge };
    assert_eq!(
        having(&long_ago),
        having(&record(Some("srv_holder"), Some("srv_standby"))),
        "in its holder's region"
    );
    let gone = record(Some("srv_gone"), None);
    assert!(!having(&gone).contains(&"srv_gone".to_owned()), "one the team no longer has");
}

/// The model's `Before`, and what `Reconcile` leaves of it: only a read of the address at the holder drops a server.
#[test]
fn an_address_may_be_routed_where_it_was_asked_for_until_it_is_read_at_the_holder() {
    let read = |holder: Option<&str>, routes: &[&str], at: Option<&str>| {
        let edge = EdgeRecord { routes: routes.iter().map(|s| id(s)).collect(), ..record(holder, None) };
        let after = edge.routes_read(at.map(id).as_ref()).into_iter();
        after.map(|id| id.to_string()).collect::<Vec<_>>()
    };
    let (a, b, c) = (Some("srv_a"), Some("srv_b"), Some("srv_c"));
    assert_eq!(read(b, &["srv_a"], a), ["srv_a", "srv_b"], "it is about to be asked for");
    assert_eq!(read(b, &["srv_a", "srv_b"], a), ["srv_a", "srv_b"], "whatever the provider said");
    assert_eq!(read(c, &["srv_a", "srv_b"], a), ["srv_a", "srv_b", "srv_c"], "the move to b may still run");
    assert_eq!(read(b, &["srv_a", "srv_b"], b), ["srv_b"], "it is there");
    assert_eq!(read(b, &["srv_a"], None), ["srv_a", "srv_b"], "at no server of Weft's");
    assert_eq!(read(a, &[], a), ["srv_a"], "an edge from before this was kept");
    assert_eq!(read(None, &[], a), ["srv_a"], "with nobody to hold it");
    assert!(read(None, &[], None).is_empty());
}

#[test]
fn orders_fit_servers_by_free_memory_then_id() {
    let capacity = |name: &str, total: u64, reserved: u64| ServerCapacity {
        id: id(name),
        labels: BTreeSet::new(),
        online: true,
        memory_total_mb: total,
        memory_reserved_mb: reserved,
    };
    let order = by_headroom(vec![
        capacity("srv_1", 2048, 0),
        capacity("srv_2", 8192, 4096),
        capacity("srv_3", 4096, 0),
        capacity("srv_0", 4096, 1024),
    ]);
    assert_eq!(order, [id("srv_2"), id("srv_3"), id("srv_0"), id("srv_1")]);
}

#[test]
fn sorts_out_the_servers_that_may_hold_it_by_free_memory_and_says_why_the_others_may_not() {
    let roomy = ServerRecord { memory_mb: Some(8192), ..server("srv_1") };
    let busy = ServerRecord { memory_mb: Some(8192), ..server("srv_2") };
    let small = ServerRecord { memory_mb: Some(2048), ..server("srv_3") };
    let draining = ServerRecord { standing: Standing::Draining, ..server("srv_4") };
    let elsewhere = server("srv_5");
    let placed = Placement {
        project: crate::ids::ProjectId::parse("prj_shop").unwrap(),
        environment: crate::env::EnvTarget::Production,
        server: id("srv_2"),
        memory_mb: 7168,
        placed_at: Timestamp::from_millis(0),
    };
    let away = server("srv_6");
    let made = ["srv_1", "srv_2", "srv_3", "srv_4"].map(|name| made_in(name, "nbg1"));
    let unsaid = CloudServer { machine: None, ..made_in("srv_7", "nbg1") };
    let made = [&made[..], &[made_in("srv_6", "ash"), unsaid]].concat();
    let all = [roomy, busy, small, draining, elsewhere, away, server("srv_7")];
    let now = Timestamp::from_millis(NOW);
    let (fit, unfit) = sort_out(&all, &[placed], &made, CloudKind::Hetzner, Some("fsn1"), now);
    assert_eq!(fit, [id("srv_1"), id("srv_3"), id("srv_2")], "8192 free, then 2048, then 1024");
    assert_eq!(unfit.get(&id("srv_4")), Some(&Unfit::Leaving));
    assert_eq!(unfit.get(&id("srv_5")), Some(&Unfit::Elsewhere));
    assert_eq!(unfit.get(&id("srv_6")), Some(&Unfit::AnotherRegion));
    assert_eq!(unfit.get(&id("srv_7")), Some(&Unfit::NotSaidYet), "it calls in, its create's answer lost");
    assert_eq!(unfit.len(), 4);
}

#[test]
fn keeps_a_fit_holder_and_standby() {
    let fit = [id("srv_3"), id("srv_1"), id("srv_2")];
    assert_eq!(choose(Some(&id("srv_1")), Some(&id("srv_2")), &fit), (Some(id("srv_1")), Some(id("srv_2"))));
}

#[test]
fn promotes_the_standby_when_the_holder_is_unfit_and_takes_the_next_server_to_stand_by() {
    let fit = [id("srv_3"), id("srv_2")];
    assert_eq!(choose(Some(&id("srv_1")), Some(&id("srv_2")), &fit), (Some(id("srv_2")), Some(id("srv_3"))));
    assert_eq!(choose(Some(&id("srv_1")), Some(&id("srv_2")), &[id("srv_2")]), (Some(id("srv_2")), None));
}

#[test]
fn replaces_an_unfit_standby_and_takes_the_first_fit_server_when_both_are_unfit() {
    let fit = [id("srv_3"), id("srv_1")];
    assert_eq!(choose(Some(&id("srv_1")), Some(&id("srv_2")), &fit), (Some(id("srv_1")), Some(id("srv_3"))));
    let others = [id("srv_4"), id("srv_3")];
    assert_eq!(
        choose(Some(&id("srv_1")), Some(&id("srv_2")), &others),
        (Some(id("srv_4")), Some(id("srv_3")))
    );
    assert_eq!(choose(Some(&id("srv_1")), Some(&id("srv_2")), &[]), (None, None));
    assert_eq!(choose(None, None, &[id("srv_2")]), (Some(id("srv_2")), None));
}

#[test]
fn the_holder_and_the_standby_are_never_one_server() {
    for holder in [None, Some("srv_1"), Some("srv_2"), Some("srv_3")] {
        for standby in [None, Some("srv_1"), Some("srv_2"), Some("srv_3")] {
            for fit in
                [vec![], vec![id("srv_1")], vec![id("srv_2"), id("srv_1")], vec![id("srv_3"), id("srv_2")]]
            {
                let (h, s) = choose(holder.map(id).as_ref(), standby.map(id).as_ref(), &fit);
                assert!(h.is_none() || h != s, "{holder:?} {standby:?} {fit:?}: {h:?} {s:?}");
                assert!(h.iter().chain(&s).all(|server| fit.contains(server)), "only fit servers");
            }
        }
    }
}

#[test]
fn gives_the_address_back_two_ttls_after_the_names_left_it() {
    let on = record(Some("srv_1"), Some("srv_2"));
    assert!(on.on());
    assert_eq!((on.given_back_at(), on.given_back_when()), (None, None));
    let off = EdgeRecord { ending: Some(Timestamp::from_millis(NOW)), ..on };
    assert!(!off.on());
    assert_eq!(off.given_back_at(), None, "names may still lead there");
    let when = "two minutes after the last of Weft's names has left it";
    assert_eq!(off.given_back_when().as_deref(), Some(when));
    let left = EdgeRecord { names_left: Some(Timestamp::from_millis(NOW + 5_000)), ..off };
    assert_eq!(left.given_back_at(), Some(Timestamp::from_millis(NOW + 125_000)));
    assert_eq!(left.given_back_when().as_deref(), Some("at 1970-01-01T00:18:45.000Z"));
}

#[test]
fn an_address_no_server_holds_leads_nobody_two_ttls_after_the_names_left_it_and_is_kept() {
    let held = record(Some("srv_1"), None);
    assert!(held.has_names());
    let nobody = record(None, None);
    assert!(nobody.on() && !nobody.has_names());
    assert_eq!(nobody.leads_nobody_at(), None, "names may still lead there");
    assert_eq!(nobody.leads_nobody_when(), "two minutes after the last of Weft's names has left it");
    let left = EdgeRecord { names_left: Some(Timestamp::from_millis(NOW + 5_000)), ..nobody };
    assert_eq!(left.leads_nobody_at(), Some(Timestamp::from_millis(NOW + 125_000)));
    assert_eq!(left.leads_nobody_when(), "at 1970-01-01T00:18:45.000Z");
    assert_eq!((left.given_back_at(), left.given_back_when()), (None, None), "edge mode is on");
    let off = EdgeRecord { ending: Some(Timestamp::from_millis(NOW)), ..held };
    assert!(!off.has_names(), "turned off, whoever holds it");
}

#[test]
fn names_its_holder_and_standby_and_no_other_server() {
    let edge = record(Some("srv_1"), Some("srv_2"));
    assert!(edge.names(&id("srv_1")) && edge.names(&id("srv_2")));
    assert!(!edge.names(&id("srv_3")));
}

#[test]
fn says_who_took_the_address_and_why() {
    let before = record(Some("srv_1"), Some("srv_2"));
    let offline = |server: &ServerId| (server == &id("srv_1")).then_some(Unfit::Offline);
    let (what, why) = changed(&before, Some(&id("srv_2")), Some(&id("srv_3")), &offline).unwrap();
    assert_eq!(what, "srv_2 took the edge address 203.0.113.50 from srv_1: srv_1 went offline");
    assert_eq!(why, "srv_3 stands by");
    let routerless = |_: &ServerId| Some(Unfit::RouterDown);
    let (what, why) = changed(&before, Some(&id("srv_2")), None, &routerless).unwrap();
    assert_eq!(what, "srv_2 took the edge address 203.0.113.50 from srv_1: srv_1's router stopped answering");
    assert_eq!(why, "nothing stands by");
    let (what, why) = changed(&before, None, None, &routerless).unwrap();
    assert_eq!(what, "no server can take the edge address 203.0.113.50: srv_1's router stopped answering");
    assert_eq!(why, "each name points at its own server until one can");
}

#[test]
fn says_who_stands_by_when_only_the_standby_changed_and_nothing_when_neither_did() {
    let before = record(Some("srv_1"), Some("srv_2"));
    let leaving = |_: &ServerId| Some(Unfit::Leaving);
    let (what, why) = changed(&before, Some(&id("srv_1")), Some(&id("srv_3")), &leaving).unwrap();
    assert_eq!(
        (what.as_str(), why.as_str()),
        ("srv_3 stands by for the edge address 203.0.113.50", "srv_2 is leaving the pool")
    );
    let (what, _) = changed(&before, Some(&id("srv_1")), None, &leaving).unwrap();
    assert_eq!(what, "nothing stands by for the edge address 203.0.113.50");
    let none = |_: &ServerId| None;
    assert_eq!(changed(&before, Some(&id("srv_1")), Some(&id("srv_2")), &none), None);
    let single = record(Some("srv_1"), None);
    assert_eq!(
        choose(Some(&id("srv_1")), None, &[id("srv_2"), id("srv_1")]),
        (Some(id("srv_1")), Some(id("srv_2")))
    );
    assert_eq!(
        changed(&single, Some(&id("srv_1")), Some(&id("srv_2")), &none),
        Some(("srv_2 stands by for the edge address 203.0.113.50".into(), "nothing stood by".into()))
    );
}

#[test]
fn says_when_edge_mode_is_turned_on_and_off() {
    let address: IpAddr = "203.0.113.50".parse().unwrap();
    let (what, why) = turned_on(address, &id("srv_1"), Some(&id("srv_2")));
    assert_eq!(what, "edge mode is on: every app answers at 203.0.113.50, held by srv_1");
    assert_eq!(why, "srv_2 stands by to take it");
    assert_eq!(turned_on(address, &id("srv_1"), None).1, "nothing stands by yet");
    assert_eq!(turned_off(address).0, "edge mode is off: 203.0.113.50 is given back");
}
