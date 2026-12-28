//! A moving app's names lead to the server it leaves until its move is led (decision 0071), as
//! `specs/tla/MovedCertificates.tla` models it.

use weft_domain::{MoveCause, MoveEvent, SpreadEvent, failover};
use weft_ports::{Allowance, DnsListing};

use super::*;

const OLD: &str = "95.217.0.1";
const NEW: &str = "95.217.0.2";

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

pub(super) fn after(seconds: u64) -> Timestamp {
    Timestamp::from_millis(NOW.as_millis() + seconds * 1_000)
}

/// shop with its production and its previews on srv_a, at `OLD`, and srv_b of the same team at `NEW`.
pub(super) fn shop_on_a() -> (World, ProjectId) {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main", "login"]);
    world.server("srv_a", "team_a", Some(OLD), 0);
    world.server("srv_b", "team_a", Some(NEW), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    world.place(&shop, EnvTarget::Preview, "srv_a");
    (world, shop)
}

impl World {
    /// The move of `project`'s `environment` from srv_a to srv_b, switched, and led nowhere yet.
    pub(super) fn switched(&self, project: &ProjectId, environment: EnvTarget) -> MoveId {
        let id = MoveId::parse(&format!("mov_{}", environment.as_str())).unwrap();
        let booking = Move {
            id: id.clone(),
            team: TeamId::parse("team_a").unwrap(),
            project: project.clone(),
            environment,
            from: server("srv_a"),
            to: server("srv_b"),
            memory_mb: weft_domain::Need::for_environment(environment).memory_mb,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: NOW,
            changed_at: NOW,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(block_on(self.servers.book(booking)).unwrap());
        for event in [MoveEvent::Stage, MoveEvent::Switch] {
            assert!(block_on(self.servers.advance(&id, event, NOW, None)).unwrap());
        }
        id
    }

    pub(super) fn lead(&self, id: &MoveId) {
        assert!(block_on(self.servers.lead(id, NOW)).unwrap());
    }

    pub(super) fn names_at(&self, id: &MoveId) -> Option<Timestamp> {
        block_on(self.servers.find_move(id)).unwrap().unwrap().names_at
    }

    pub(super) fn pass(&self, now: Timestamp) -> Pass {
        block_on(self.names(false).reconcile(now)).unwrap()
    }
}

/// shop's names, in name order: its production's at `production`, as the preview of main is, and login's at `previews`.
fn shops(production: &[&str], previews: &[&str]) -> Vec<(String, Vec<String>)> {
    let mut names = vec![
        entry(&prev("prj_shop", "login", "shop"), previews),
        entry(&prev("prj_shop", "main", "shop"), production),
        entry(&prod("prj_shop", "shop"), production),
    ];
    names.sort();
    names
}

#[test]
fn a_moving_apps_names_stay_at_the_server_it_leaves_until_its_move_is_led() {
    let cases = [(EnvTarget::Production, shops(&[NEW], &[OLD])), (EnvTarget::Preview, shops(&[OLD], &[NEW]))];
    for (environment, led) in cases {
        let (world, shop) = shop_on_a();
        let id = world.switched(&shop, environment);
        let last = world.pass(NOW);
        assert_eq!(world.wanted(false), shops(&[OLD], &[OLD]), "{environment:?} switched, and not led");
        assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")), [OLD.parse::<IpAddr>().unwrap()]);
        assert_eq!(world.names_at(&id), None, "its names have not moved");
        let settled = || block_on(world.names(false).settled(&last, NOW)).unwrap();
        assert!(settled(), "there is nothing to ask the provider for until it is led");
        assert!(block_on(world.servers.advance(&id, MoveEvent::Start, NOW, None)).unwrap());
        assert_eq!(world.wanted(false), shops(&[OLD], &[OLD]), "{environment:?} runs there, and is not led");
        assert!(settled());
        world.lead(&id);
        assert!(!settled());
        assert_eq!(world.pass(after(30)).wanted.len(), 3);
        assert_eq!(world.wanted(false), led, "{environment:?} led");
        assert_eq!(world.names_at(&id), Some(after(30)));
    }
}

#[test]
fn a_moving_production_that_is_spread_keeps_its_other_servers_in_its_names_all_the_time() {
    let (world, shop) = shop_on_a();
    world.server("srv_c", "team_a", Some("95.217.0.3"), 0);
    let spread = Spread {
        team: TeamId::parse("team_a").unwrap(),
        project: shop.clone(),
        server: server("srv_c"),
        memory_mb: 256,
        phase: SpreadPhase::Starting,
        made_at: NOW,
        left_at: None,
    };
    assert!(block_on(world.servers.spread(spread, failover::cutoff(NOW))).unwrap());
    assert!(block_on(world.servers.advance_spread(&shop, &server("srv_c"), SpreadEvent::Serve)).unwrap());
    let id = world.switched(&shop, EnvTarget::Production);
    assert_eq!(world.wanted(false), shops(&[OLD, "95.217.0.3"], &[OLD]));
    world.lead(&id);
    assert_eq!(world.wanted(false), shops(&[NEW, "95.217.0.3"], &[OLD]));
}

/// A provider under which `led` is led as the first name is published: after the pass has read where apps run.
struct LedMeanwhile<'a> {
    world: &'a World,
    led: &'a MoveId,
}

impl Dns for LedMeanwhile<'_> {
    const ALLOWANCE: Option<Allowance> = None;

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        self.world.dns.listed().await
    }

    async fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        self.world.servers.lead(self.led, NOW).await.unwrap();
        self.world.dns.publish(name, addresses).await
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.world.dns.add_challenge(name, value).await
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.world.dns.remove_challenge(name, value).await
    }
}

/// The step `Record` of the model, which must not go by a lead it reads after `PassReads` (`must-fail-reread`): the ten
/// minutes of forwarding would run while the names are still at the old server.
#[test]
fn a_pass_records_nothing_for_a_move_led_while_it_runs_and_the_next_one_does() {
    let (world, shop) = shop_on_a();
    let id = world.switched(&shop, EnvTarget::Production);
    let dns = LedMeanwhile { world: &world, led: &id };
    let World { projects, deployments, servers, abuse, .. } = &world;
    let pass = Names { projects, deployments, servers, dns: &dns, abuse, domains: OURS, private: false };
    block_on(pass.reconcile(NOW)).unwrap();
    let production = || world.dns.addresses(&prod("prj_shop", "shop"));
    assert!(block_on(world.servers.find_move(&id)).unwrap().unwrap().led_at.is_some());
    assert_eq!(production(), [OLD.parse::<IpAddr>().unwrap()], "where it led as the pass read");
    assert_eq!(world.names_at(&id), None);
    world.pass(after(30));
    assert_eq!(production(), [NEW.parse::<IpAddr>().unwrap()]);
    assert_eq!(world.names_at(&id), Some(after(30)));
}

/// The names may follow a lead that lands before the pass reads where apps run; the record waits for the next all the
/// same.
#[test]
fn a_pass_records_nothing_for_a_move_led_after_it_read_the_moves_though_its_names_moved() {
    let (world, shop) = shop_on_a();
    let id = world.switched(&shop, EnvTarget::Production);
    let led = id.clone();
    world.servers.after_the_next_read(move |servers| {
        assert!(block_on(servers.lead(&led, NOW)).unwrap());
    });
    world.pass(NOW);
    assert_eq!(world.wanted(false), shops(&[NEW], &[OLD]));
    assert_eq!(world.names_at(&id), None);
    world.pass(after(30));
    assert_eq!(world.names_at(&id), Some(after(30)));
}

/// As for any app on such a server: one that never said where it is, or is retired, is pointed at by nothing. The store
/// retires none that a move still touches, so a retired one is made here by hand.
#[test]
fn a_name_that_waits_at_an_old_server_with_no_address_or_retired_leads_nowhere() {
    let (world, shop) = shop_on_a();
    let id = world.switched(&shop, EnvTarget::Production);
    let srv_a = server("srv_a");
    assert!(block_on(world.servers.stand(&srv_a, Standing::Active, Standing::Draining, true)).unwrap());
    assert!(!block_on(world.servers.retire(&srv_a)).unwrap(), "its move is not over");
    assert_eq!(world.wanted(false), shops(&[OLD], &[OLD]), "it still leads there while it drains");
    let moving = block_on(world.servers.find_move(&id)).unwrap().unwrap();
    let placements = as_led(block_on(world.servers.placements()).unwrap(), &[moving]);
    let mut team = block_on(world.servers.list(&TeamId::parse("team_a").unwrap())).unwrap();
    let production =
        |team: &[ServerRecord]| named_at(team, &placements, &[], &shop, EnvTarget::Production, NOW);
    assert_eq!(production(&team), BTreeSet::from([OLD.parse().unwrap()]));
    team.iter_mut().find(|s| s.id == srv_a).unwrap().standing = Standing::Retired;
    assert_eq!(production(&team), BTreeSet::new());

    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", None, 0);
    world.server("srv_b", "team_a", Some(NEW), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    assert_eq!(world.wanted(false), [], "before its move");
    world.switched(&shop, EnvTarget::Production);
    assert_eq!(world.wanted(false), []);
}

fn at(all: &[&str]) -> BTreeSet<IpAddr> {
    all.iter().map(|address| address.parse().unwrap()).collect()
}

impl World {
    /// `name` listed at `addresses`, whatever Weft wants, and every change of it refused from now on.
    pub(super) fn stuck(&self, name: &str, addresses: &[&str]) {
        self.dns.accept(name);
        block_on(self.dns.publish(name, &at(addresses))).unwrap();
        self.dns.refuse(name);
    }
}

/// The model's `must-fail-kept`: the ten minutes would run, and the old server forget the app, with the name still there.
/// Every change a team makes asks whether a pass is due: none is for the refused name alone.
#[test]
fn a_move_is_not_recorded_as_followed_while_the_dns_refuses_to_take_the_apps_name_from_the_server_it_leaves()
{
    let names = [
        (EnvTarget::Production, prod("prj_shop", "shop")),
        (EnvTarget::Preview, prev("prj_shop", "login", "shop")),
    ];
    for (environment, name) in names {
        let (world, shop) = shop_on_a();
        world.pass(NOW);
        let id = world.switched(&shop, environment);
        world.lead(&id);
        world.dns.refuse(&name);
        let settled = |last: &Pass| block_on(world.names(false).settled(last, NOW)).unwrap();
        for seconds in [30, 60] {
            let pass = world.pass(after(seconds));
            assert_eq!(world.dns.addresses(&name), [OLD.parse::<IpAddr>().unwrap()]);
            assert_eq!(world.names_at(&id), None, "{environment:?}, after {seconds} seconds");
            assert_eq!(pass.moves_kept, BTreeSet::from([id.clone()]));
            assert!(settled(&pass), "{environment:?}: nothing is left but the refused name");
        }
        world.dns.accept(&name);
        let pass = world.pass(after(90));
        assert_eq!(world.dns.addresses(&name), [NEW.parse::<IpAddr>().unwrap()]);
        assert_eq!(world.names_at(&id), Some(after(90)), "{environment:?}");
        assert!(pass.moves_kept.is_empty() && settled(&pass));
    }
}

#[test]
fn a_refused_name_that_is_not_the_moving_apps_or_not_at_the_server_it_leaves_holds_up_no_move() {
    let production = prod("prj_shop", "shop");
    let cases = [
        ("another app's", prod("prj_blog", "blog"), vec![OLD]),
        ("the project's other environment's", prev("prj_shop", "login", "shop"), vec![OLD]),
        ("its owner's own record", production.clone(), vec![]),
        ("at another address only", production, vec!["95.217.0.9"]),
    ];
    for (whose, name, listed) in cases {
        let world = World::default();
        let shop = world.project("prj_shop", "team_a", "shop", &["main", "login"]);
        let blog = world.project("prj_blog", "team_a", "blog", &["main"]);
        world.server("srv_a", "team_a", Some(OLD), 0);
        world.server("srv_b", "team_a", Some(NEW), 0);
        world.place(&shop, EnvTarget::Production, "srv_a");
        for (elsewhere, environment) in [(&shop, EnvTarget::Preview), (&blog, EnvTarget::Production)] {
            world.place(elsewhere, environment, "srv_b");
        }
        world.pass(NOW);
        let id = world.switched(&shop, EnvTarget::Production);
        world.lead(&id);
        world.stuck(&name, &listed);
        let pass = world.pass(after(30));
        assert_eq!(pass.refused.len(), 1, "{whose}");
        assert_eq!(world.dns.addresses(&name), Vec::from_iter(at(&listed)), "{whose}");
        assert_eq!((pass.moves_kept.len(), world.names_at(&id)), (0, Some(after(30))), "{whose}");
    }
}

#[test]
fn a_server_left_that_never_said_its_address_holds_up_no_move() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", None, 0);
    world.server("srv_b", "team_a", Some(NEW), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    let id = world.switched(&shop, EnvTarget::Production);
    world.lead(&id);
    world.stuck(&prod("prj_shop", "shop"), &[OLD]);
    assert_eq!(world.pass(after(30)).refused.len(), 1);
    assert_eq!(world.names_at(&id), Some(after(30)));
}

/// What a change that was cut off half way leaves. Of a production that is spread, the address of the server it leaves may
/// be a serving spread's too, where both are behind one: the name belongs there still.
#[test]
fn a_refused_name_at_the_old_server_and_the_new_one_holds_a_move_up_unless_it_is_still_wanted_there() {
    let name = prod("prj_shop", "shop");
    for (other, held_up) in [("95.217.0.3", true), (OLD, false)] {
        let (world, shop) = shop_on_a();
        world.server("srv_c", "team_a", Some(other), 0);
        super::spreads::spread(&world, &shop, "srv_c", &[SpreadEvent::Serve]);
        world.pass(NOW);
        let id = world.switched(&shop, EnvTarget::Production);
        world.lead(&id);
        world.stuck(&name, &[OLD, NEW, "95.217.0.9"]);
        let pass = world.pass(after(10));
        assert_eq!(pass.refused.len(), 1);
        assert_eq!(pass.moves_kept.contains(&id), held_up, "the spread is at {other}");
        assert_eq!(world.names_at(&id), (!held_up).then(|| after(10)), "the spread is at {other}");
        world.dns.accept(&name);
        world.pass(after(20));
        assert_eq!(world.dns.addresses(&name), Vec::from_iter(at(&[NEW, other])));
        assert_eq!(world.names_at(&id), Some(after(if held_up { 20 } else { 10 })));
    }
}
