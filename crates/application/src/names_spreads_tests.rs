//! A production spread across its team's servers (decision 0178): its names point at its home and each spread
//! serving it whose agent is calling, and a pass records when they first left a leaving spread.

use weft_domain::{SpreadEvent, failover};
use weft_ports::SpreadStore;

use super::moves::after;
use super::*;

/// shop's production spread to `server`, then taken on by each of `events`.
pub(super) fn spread(world: &World, shop: &ProjectId, server: &str, events: &[SpreadEvent]) {
    let server = ServerId::parse(server).unwrap();
    let made = Spread {
        team: TeamId::parse("team_a").unwrap(),
        project: shop.clone(),
        server: server.clone(),
        memory_mb: 256,
        phase: SpreadPhase::Starting,
        made_at: NOW,
        left_at: None,
    };
    assert!(block_on(world.servers.spread(made, failover::cutoff(NOW))).unwrap(), "spread to {server}");
    for event in events {
        assert!(
            block_on(world.servers.advance_spread(shop, &server, *event)).unwrap(),
            "{event:?} on {server}"
        );
    }
}

/// shop's production on srv_a, with srv_a to srv_d at .1 to .4.
fn shop_on_a(world: &World) -> ProjectId {
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    for (id, address) in [("srv_a", "95.217.0.1"), ("srv_b", "95.217.0.2"), ("srv_c", "95.217.0.3")] {
        world.server(id, "team_a", Some(address), 0);
    }
    world.server("srv_d", "team_a", Some("95.217.0.4"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    shop
}

#[test]
fn points_a_production_at_its_home_and_each_spread_serving_it_but_no_spread_starting_or_leaving() {
    let world = World::default();
    let shop = shop_on_a(&world);
    spread(&world, &shop, "srv_b", &[SpreadEvent::Serve]);
    spread(&world, &shop, "srv_c", &[]);
    spread(&world, &shop, "srv_d", &[SpreadEvent::Serve, SpreadEvent::End]);
    let both = ["95.217.0.1", "95.217.0.2"];
    // main's preview name is production's build, so it points where production runs.
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_shop", "main", "shop"), &both), entry(&prod("prj_shop", "shop"), &both)]
    );
}

#[test]
fn leaves_out_a_server_quiet_as_long_as_a_failover_waits_and_keeps_the_home_when_every_one_is() {
    let world = World::default();
    let shop = shop_on_a(&world);
    spread(&world, &shop, "srv_b", &[SpreadEvent::Serve]);
    let quiet = failover::FAIL_AFTER.as_millis() as u64;
    world.server("srv_b", "team_a", Some("95.217.0.2"), quiet);
    let home = ["95.217.0.1"];
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_shop", "main", "shop"), &home), entry(&prod("prj_shop", "shop"), &home)]
    );
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.server("srv_a", "team_a", Some("95.217.0.1"), quiet);
    let spread_alone = ["95.217.0.2"];
    assert_eq!(
        world.wanted(false),
        [
            entry(&prev("prj_shop", "main", "shop"), &spread_alone),
            entry(&prod("prj_shop", "shop"), &spread_alone)
        ],
        "the home has gone quiet, its spread still calls"
    );
    world.server("srv_b", "team_a", Some("95.217.0.2"), quiet);
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_shop", "main", "shop"), &home), entry(&prod("prj_shop", "shop"), &home)]
    );
}

#[test]
fn a_preview_points_at_its_own_server_alone_whatever_production_spreads() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "login"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    world.place(&shop, EnvTarget::Preview, "srv_a");
    spread(&world, &shop, "srv_b", &[SpreadEvent::Serve]);
    let zone = world.wanted(false);
    assert!(zone.contains(&entry(&prev("prj_shop", "login", "shop"), &["95.217.0.1"])), "{zone:?}");
    assert!(zone.contains(&entry(&prod("prj_shop", "shop"), &["95.217.0.1", "95.217.0.2"])), "{zone:?}");
}

#[test]
fn a_pass_records_when_the_names_first_left_a_spread_that_was_leaving_when_it_read() {
    let world = World::default();
    let shop = shop_on_a(&world);
    spread(&world, &shop, "srv_b", &[SpreadEvent::Serve]);
    let left_at = || {
        let all = block_on(world.servers.spreads()).unwrap();
        all.into_iter().find(|s| s.server.as_str() == "srv_b").unwrap().left_at
    };
    let shop_host = prod("prj_shop", "shop");
    block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(left_at(), None, "serving: the names point at it");
    assert_eq!(world.dns.addresses(&shop_host).len(), 2);
    let srv_b = ServerId::parse("srv_b").unwrap();
    assert!(block_on(world.servers.advance_spread(&shop, &srv_b, SpreadEvent::End)).unwrap());
    let later = Timestamp::from_millis(NOW.as_millis() + 1_000);
    block_on(world.names(false).reconcile(later)).unwrap();
    assert_eq!(world.dns.addresses(&shop_host), ["95.217.0.1".parse::<IpAddr>().unwrap()]);
    assert_eq!(left_at(), Some(later));
    block_on(world.names(false).reconcile(Timestamp::from_millis(NOW.as_millis() + 2_000))).unwrap();
    assert_eq!(left_at(), Some(later), "the first time is kept");
}

/// Read the other way round, the names would point at srv_a alone, which has failed (`specs/tla/SpreadTable.tla`).
#[test]
fn names_the_server_left_running_the_app_when_a_failover_lands_while_they_are_worked_out() {
    let world = World::default();
    let shop = shop_on_a(&world);
    spread(&world, &shop, "srv_b", &[SpreadEvent::Serve]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), failover::FAIL_AFTER.as_millis() as u64);
    let home = block_on(world.servers.placements()).unwrap().remove(0);
    world.servers.after_the_next_read(move |servers| {
        let to = ServerId::parse("srv_b").unwrap();
        let failing =
            servers.fail_over(&home, &to, home.memory_mb, failover::cutoff(NOW), NOW, "srv_a failed");
        assert!(block_on(failing).unwrap(), "shop starts again on srv_b");
    });
    let left = ["95.217.0.2"];
    assert_eq!(
        world.wanted(false),
        [entry(&prev("prj_shop", "main", "shop"), &left), entry(&prod("prj_shop", "shop"), &left)]
    );
}

/// shop's production on srv_a, its names published at srv_b too, and the spread there leaving.
fn leaving_b(world: &World) -> ProjectId {
    let shop = shop_on_a(world);
    spread(world, &shop, "srv_b", &[SpreadEvent::Serve]);
    world.pass(NOW);
    let srv_b = ServerId::parse("srv_b").unwrap();
    assert!(block_on(world.servers.advance_spread(&shop, &srv_b, SpreadEvent::End)).unwrap());
    shop
}

fn left_b(world: &World) -> Option<Timestamp> {
    let all = block_on(world.servers.spreads()).unwrap();
    all.into_iter().find(|s| s.server.as_str() == "srv_b").unwrap().left_at
}

/// As a move is (`specs/tla/MovedCertificates.tla`, `must-fail-kept`): the spread would go with the name still at its
/// server.
#[test]
fn a_spread_is_not_recorded_as_left_while_the_dns_refuses_to_take_productions_name_from_its_server() {
    let world = World::default();
    let shop = leaving_b(&world);
    let name = prod("prj_shop", "shop");
    world.dns.refuse(&name);
    let settled = |last: &Pass| block_on(world.names(false).settled(last, NOW)).unwrap();
    for seconds in [30, 60] {
        let pass = world.pass(after(seconds));
        assert_eq!(world.dns.addresses(&name).len(), 2, "still at the server it leaves");
        assert_eq!(left_b(&world), None, "after {seconds} seconds");
        assert_eq!(pass.spreads_kept, BTreeSet::from([(shop.clone(), ServerId::parse("srv_b").unwrap())]));
        assert!(settled(&pass), "nothing is left but the refused name");
    }
    world.dns.accept(&name);
    let pass = world.pass(after(90));
    assert_eq!(world.dns.addresses(&name), ["95.217.0.1".parse::<IpAddr>().unwrap()]);
    assert_eq!(left_b(&world), Some(after(90)));
    assert!(pass.spreads_kept.is_empty() && settled(&pass));
}

#[test]
fn a_refused_name_that_is_not_productions_or_not_at_the_spreads_server_holds_up_no_spread() {
    let production = prod("prj_shop", "shop");
    let cases: [(_, _, &[&str]); 4] = [
        ("another app's", prod("prj_blog", "blog"), &["95.217.0.2"]),
        ("a preview's", prev("prj_shop", "login", "shop"), &["95.217.0.2"]),
        ("its owner's own record", production.clone(), &[]),
        ("at another address only", production, &["95.217.0.9"]),
    ];
    for (whose, name, listed) in cases {
        let world = World::default();
        for (project, app) in [("prj_blog", "blog"), ("prj_shop", "shop")] {
            let branches: &[&str] = if app == "shop" { &["main", "login"] } else { &["main"] };
            let project = world.project(project, "team_a", app, branches);
            world.place(&project, EnvTarget::Production, "srv_a");
            world.place(&project, EnvTarget::Preview, "srv_a");
        }
        for (server, address) in [("srv_a", "95.217.0.1"), ("srv_b", "95.217.0.2")] {
            world.server(server, "team_a", Some(address), 0);
        }
        let shop = id("prj_shop");
        spread(&world, &shop, "srv_b", &[SpreadEvent::Serve, SpreadEvent::End]);
        world.stuck(&name, listed);
        let pass = world.pass(after(30));
        assert_eq!(pass.refused.len(), 1, "{whose}");
        assert_eq!((pass.spreads_kept.len(), left_b(&world)), (0, Some(after(30))), "{whose}");
    }
}

#[test]
fn a_spreads_server_that_never_said_its_address_holds_up_no_spread() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", None, 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    spread(&world, &shop, "srv_b", &[SpreadEvent::Serve, SpreadEvent::End]);
    world.stuck(&prod("prj_shop", "shop"), &["95.217.0.2"]);
    assert_eq!(world.pass(after(30)).refused.len(), 1);
    assert_eq!(left_b(&world), Some(after(30)));
}
