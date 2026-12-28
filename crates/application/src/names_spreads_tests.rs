//! A production spread across its team's servers (decision 0178): its names point at its home and each spread
//! serving it whose agent is calling, and a pass records when they first left a leaving spread.

use weft_domain::{SpreadEvent, failover};
use weft_ports::SpreadStore;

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
