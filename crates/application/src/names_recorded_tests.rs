//! The record a pass leaves of where each name is published (decision 0210), held to `specs/tla/CertificateOrders.tla`:
//! `Record`, `Cut` and `WriteRefused`, on one control plane and on two.

use std::sync::Arc;

use weft_ports::{Allowance, DnsListing, PublishedName, PublishedNameStore};

use super::*;

const A: &str = "95.217.0.1";
const B: &str = "95.217.0.2";

/// Each name the store says is published, whose it is and where, in name order.
fn record(world: &World) -> Vec<(String, String, Vec<String>)> {
    let said = |kept: PublishedName| {
        let at = kept.addresses.iter().map(ToString::to_string).collect();
        (kept.name, kept.team.to_string(), at)
    };
    block_on(world.servers.published_names()).unwrap().into_iter().map(said).collect()
}

/// `names`, each of `team` and at `at`, in name order.
fn at(team: &str, mut names: Vec<String>, at: &str) -> Vec<(String, String, Vec<String>)> {
    names.sort();
    names.into_iter().map(|name| (name, team.to_owned(), vec![at.to_owned()])).collect()
}

fn shops_names() -> Vec<String> {
    vec![prod("prj_shop", "shop"), prev("prj_shop", "main", "shop")]
}

fn teams(ids: &[&str]) -> BTreeSet<TeamId> {
    ids.iter().map(|id| TeamId::parse(id).unwrap()).collect()
}

fn pass(world: &World) -> Pass {
    block_on(world.names(false).reconcile(NOW)).unwrap()
}

/// shop of team_a, live on srv_a at `A`.
fn shop() -> (World, ProjectId) {
    let world = World::default();
    let shop = world.project("prj_shop", "team_a", "shop", &["main"]);
    world.server("srv_a", "team_a", Some(A), 0);
    (world, shop)
}

#[test]
fn records_the_names_it_set_and_those_it_found_right_and_says_whose_record_changed() {
    let (world, _) = shop();
    // Somebody made this one by hand, as it should be: the pass has nothing to write there.
    let found = prod("prj_shop", "shop");
    block_on(world.dns.publish(&found, &BTreeSet::from([A.parse().unwrap()]))).unwrap();
    let first = pass(&world);
    assert!(!first.changed.iter().any(|change| change.name == found), "{:?}", first.changed);
    assert_eq!(first.recorded, teams(&["team_a"]));
    assert_eq!(record(&world), at("team_a", shops_names(), A));

    world.project("prj_blog", "team_b", "blog", &["main"]);
    world.server("srv_b", "team_b", Some(B), 0);
    assert_eq!(pass(&world).recorded, teams(&["team_b"]), "shop's names are where they were");
    let blogs = vec![prod("prj_blog", "blog"), prev("prj_blog", "main", "blog")];
    let mut both = [at("team_a", shops_names(), A), at("team_b", blogs, B)].concat();
    both.sort();
    assert_eq!(record(&world), both);

    world.server("srv_a", "team_a", Some("95.217.0.3"), 0);
    assert_eq!(pass(&world).recorded, teams(&["team_a"]));
    let shops = record(&world).into_iter().filter(|(_, team, _)| team == "team_a").collect::<Vec<_>>();
    assert_eq!(shops, at("team_a", shops_names(), "95.217.0.3"));
}

#[test]
fn a_pass_that_changes_no_record_writes_nothing_and_names_no_team() {
    let (world, _) = shop();
    assert_eq!(pass(&World::default()).recorded, teams(&[]), "nothing to publish");
    pass(&world);
    let writes = world.servers.published_writes();
    assert_eq!(writes, 1);
    for _ in 0..3 {
        assert_eq!(pass(&world).recorded, teams(&[]));
    }
    assert_eq!(world.servers.published_writes(), writes);
}

#[test]
fn forgets_the_names_of_a_project_taken_down_made_private_or_deleted() {
    let gone: [fn(&World, &ProjectId); 3] = [
        passes::taken_down,
        |world, shop| {
            let private = AccessPolicy { private: true, ..AccessPolicy::default() };
            block_on(weft_testkit::with_access(&world.projects, shop, &private)).unwrap();
        },
        |world, _| {
            let team = TeamId::parse("team_a").unwrap();
            assert!(world.projects.forget_project(&team, &slug("shop")).is_some());
        },
    ];
    for goes in gone {
        let (world, shop) = shop();
        world.project("prj_docs", "team_a", "docs", &["main"]);
        pass(&world);
        assert_eq!(record(&world).len(), 4);
        goes(&world, &shop);
        assert_eq!(pass(&world).recorded, teams(&["team_a"]));
        let docs = vec![prod("prj_docs", "docs"), prev("prj_docs", "main", "docs")];
        assert_eq!(record(&world), at("team_a", docs, A));
    }
}

/// The model's `WriteRefused`: where such a name leads is its owner's to say.
#[test]
fn keeps_no_record_of_a_name_the_provider_refuses() {
    let (world, _) = shop();
    let owned = prod("prj_shop", "shop");
    world.dns.refuse(&owned);
    assert_eq!(pass(&world).refused.len(), 1);
    let preview = vec![prev("prj_shop", "main", "shop")];
    assert_eq!(record(&world), at("team_a", preview.clone(), A));

    // One that was Weft's, and that the provider will not move any more.
    world.dns.refuse(&preview[0]);
    world.server("srv_a", "team_a", Some(B), 0);
    assert_eq!(pass(&world).refused.len(), 2);
    assert_eq!(record(&world), []);
}

/// A provider that takes the names a pass sets, and whose answer to the last of them is lost.
struct AnswerLost<'a>(&'a MemoryDns, String);

impl Dns for AnswerLost<'_> {
    const ALLOWANCE: Option<Allowance> = None;

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        self.0.listed().await
    }

    async fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        self.0.publish(name, addresses).await?;
        match name == self.1 {
            true => Err(DnsError::Unavailable("the answer was lost".to_owned())),
            false => Ok(()),
        }
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.add_challenge(name, value).await
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.remove_challenge(name, value).await
    }
}

/// The model's `Cut` between `Write` and `Record`, and what `must-fail-unrecorded` leaves out.
#[test]
fn a_pass_cut_off_before_it_records_is_put_right_by_the_next_though_that_changes_no_name() {
    let (world, _) = shop();
    let last = shops_names().into_iter().max().unwrap();
    let dns = AnswerLost(&world.dns, last);
    let World { projects, deployments, servers, abuse, .. } = &world;
    let cut = Names { projects, deployments, servers, dns: &dns, abuse, domains: OURS, private: false };
    assert!(block_on(cut.reconcile(NOW)).is_err());
    for name in shops_names() {
        assert_eq!(world.dns.addresses(&name), [A.parse::<IpAddr>().unwrap()], "{name} is published");
    }
    assert_eq!(record(&world), [], "and nothing says so");

    let next = pass(&world);
    assert_eq!((next.changed.len(), next.recorded), (0, teams(&["team_a"])));
    assert_eq!(record(&world), at("team_a", shops_names(), A));
}

/// Two planes of the model: one reads where the app runs, the other then moves its names and records it, and the first
/// records what it read. The word is out of date, and says only where the name has been published.
#[test]
fn a_pass_that_read_before_another_control_planes_wrote_is_put_right_by_the_next() {
    let (world, _) = shop();
    pass(&world);
    let world = Arc::new(world);
    let other = Arc::clone(&world);
    world.servers.after_the_next_look(move |_| {
        other.server("srv_a", "team_a", Some(B), 0);
        assert_eq!(pass(&other).recorded, teams(&["team_a"]));
        assert_eq!(record(&other), at("team_a", shops_names(), B));
    });
    let late = pass(&world);
    assert_eq!((late.changed.len(), late.recorded), (0, teams(&["team_a"])), "it found the names at A");
    assert_eq!(record(&world), at("team_a", shops_names(), A));
    assert_eq!(world.dns.addresses(&prod("prj_shop", "shop")), [B.parse::<IpAddr>().unwrap()]);

    let next = pass(&world);
    assert_eq!((next.changed.len(), next.recorded), (0, teams(&["team_a"])));
    assert_eq!(record(&world), at("team_a", shops_names(), B));
    assert_eq!(pass(&world).recorded, teams(&[]), "and there it rests");
}
