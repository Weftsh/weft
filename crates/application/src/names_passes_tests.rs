//! What a pass does first, and when the next has nothing to ask the provider for.

use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_ports::{Allowance, DnsListing, EdgeStore, EdgeWritten, StoredChallenge};

use super::edge::edge_on;
use super::*;

/// A provider that removes names and takes no new ones, as one whose calls run out on the way through a long pass.
struct RemovesOnly<'a>(&'a MemoryDns);

impl Dns for RemovesOnly<'_> {
    const ALLOWANCE: Option<Allowance> = None;

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        self.0.listed().await
    }

    async fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        match addresses.is_empty() {
            true => self.0.publish(name, addresses).await,
            false => Err(DnsError::Limited { said: "no more today".to_owned(), wait: None }),
        }
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.add_challenge(name, value).await
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.remove_challenge(name, value).await
    }
}

pub(super) fn taken_down(world: &World, project: &ProjectId) {
    let (by, reason) = (TakenDownBy::Operator, "Phishing".to_owned());
    let takedown = Takedown { project: project.clone(), by, reason, at: NOW };
    block_on(world.abuse.take_down(&takedown)).unwrap();
}

/// A takedown's names, `shop`'s, sort after the hundreds another team may be making at the same time.
#[test]
fn a_project_taken_down_loses_its_names_before_any_other_gets_its_own() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")).len(), 1);
    world.project("prj_api", "team_a", "api", &["main", "fix"]);
    taken_down(&world, &shop);
    let dns = RemovesOnly(&world.dns);
    let World { projects, deployments, servers, abuse, .. } = &world;
    let pass = Names { projects, deployments, servers, dns: &dns, abuse, domains: OURS, private: false };
    let ended = block_on(pass.reconcile(NOW));
    assert!(matches!(ended, Err(NamesError::Dns(DnsError::Limited { .. }))), "{ended:?}");
    for gone in [prod("prj_shop", "shop"), prev("prj_shop", "main", "shop")] {
        assert!(world.dns.addresses(&gone).is_empty(), "{gone}");
    }
}

#[test]
fn a_pass_has_settled_everything_until_something_would_move_a_name_or_a_challenges_value() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    let pass = |now| block_on(world.names(false).reconcile(now)).unwrap();
    let settled = |last: &Pass, now| block_on(world.names(false).settled(last, now)).unwrap();
    let first = pass(NOW);
    assert!(settled(&first, NOW));
    // Its agent calls in again, and a team changes something of its own: nobody's name moves.
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_other", "team_b", Some("95.217.0.9"), 0);
    assert!(settled(&first, NOW));
    // The server is at another address.
    world.server("srv_a", "team_a", Some("95.217.0.2"), 0);
    assert!(!settled(&first, NOW));
    let moved = pass(NOW);
    // A challenge's value is kept for a while, then no more.
    let value: String = std::iter::repeat_n('a', 42).chain(std::iter::once('A')).collect();
    let until = Timestamp::from_millis(NOW.as_millis() + 1_000);
    let (server, name) = (ServerId::parse("srv_a").unwrap(), "_acme-challenge.weft.page".to_owned());
    block_on(world.servers.store_challenge(StoredChallenge { server, name, value, until }, NOW)).unwrap();
    assert!(!settled(&moved, NOW));
    let proving = pass(NOW);
    assert!(settled(&proving, NOW));
    assert!(!settled(&proving, until), "its value is to be taken down");
    let proved = pass(until);
    assert!(settled(&proved, until));
    taken_down(&world, &shop);
    assert!(!settled(&proved, until));
}

/// The end of a move waits for a pass to say its app's names point at the new server, even where that changes no name
/// (a team's edge address, which every name of the team points at whichever server runs the app). None is due before the
/// move is led.
#[test]
fn a_pass_is_due_while_a_moves_names_are_not_recorded_as_pointing_at_its_new_server() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    world.place(&shop, EnvTarget::Production, "srv_a");
    edge_on(&world.servers);
    let id = MoveId::parse("mov_1").unwrap();
    block_on(world.servers.book(weft_domain::Move {
        id: id.clone(),
        team: TeamId::parse("team_a").unwrap(),
        project: shop,
        environment: EnvTarget::Production,
        from: ServerId::parse("srv_a").unwrap(),
        to: ServerId::parse("srv_b").unwrap(),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: weft_domain::MoveCause::Drain,
        booked_at: NOW,
        changed_at: NOW,
        names_at: None,
        led_at: None,
        why: None,
    }))
    .unwrap();
    let last = block_on(world.names(false).reconcile(NOW)).unwrap();
    for event in [weft_domain::MoveEvent::Stage, weft_domain::MoveEvent::Switch] {
        assert!(block_on(world.servers.advance(&id, event, NOW, None)).unwrap());
    }
    let names_at = || block_on(world.servers.find_move(&id)).unwrap().unwrap().names_at;
    assert!(block_on(world.names(false).settled(&last, NOW)).unwrap(), "nothing to record until it is led");
    block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(names_at(), None, "switched, and not led");
    assert!(block_on(world.servers.lead(&id, NOW)).unwrap());
    assert_eq!(block_on(world.names(false).wanted(NOW)).unwrap(), last.wanted, "no name moves");
    assert!(!block_on(world.names(false).settled(&last, NOW)).unwrap());
    let recorded = block_on(world.names(false).reconcile(NOW)).unwrap();
    assert_eq!(names_at(), Some(NOW));
    assert!(block_on(world.names(false).settled(&recorded, NOW)).unwrap());
}

/// Every change a team makes asks whether a pass is due, and a pass lists all there is at the provider: a name it refuses
/// for days would have it listed after each. The pass every half minute tries the name again.
#[test]
fn a_pass_that_kept_an_edge_for_a_refused_name_alone_has_settled_everything_until_something_else_changes() {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some("95.217.0.1"), 0);
    world.server("srv_b", "team_a", Some("95.217.0.2"), 0);
    let edge = edge_on(&world.servers);
    world.pass(NOW);
    let settled = |last: &Pass| block_on(world.names(false).settled(last, NOW)).unwrap();
    let production = prod("prj_shop", "shop");
    world.dns.refuse(&production);
    let none = block_on(world.servers.choose_edge(&edge.team, edge.revision, None, None)).unwrap();
    let EdgeWritten::Done(unheld) = none else { panic!("{none:?}") };
    let kept = world.pass(NOW);
    assert_eq!(kept.edges_kept.len(), 1);
    assert!(settled(&kept), "nothing is left but the refused name");
    // A name moves.
    world.place(&shop, EnvTarget::Production, "srv_b");
    assert!(!settled(&kept));
    let kept = world.pass(NOW);
    assert!(settled(&kept));
    // The edge changes, and no name's place with it.
    block_on(world.servers.end_edge(&edge.team, unheld.revision, NOW)).unwrap();
    assert_eq!(block_on(world.names(false).wanted(NOW)).unwrap(), kept.wanted);
    assert!(!settled(&kept), "it is another edge than the pass kept");
    let kept = world.pass(NOW);
    assert!(settled(&kept));
    // The provider takes the change again, which only the pass every so often finds out.
    world.dns.accept(&production);
    assert!(settled(&kept));
    let done = world.pass(NOW);
    assert!(done.edges_kept.is_empty() && settled(&done));
    assert_eq!(block_on(world.servers.edge(&edge.team)).unwrap().unwrap().names_left, Some(NOW));
}
