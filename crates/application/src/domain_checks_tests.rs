use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
use weft_domain::Resolved;
use weft_testkit::block_on;

use super::*;

const HOST: &str = "shop.weft.sh";

fn address(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn domain(text: &str) -> CustomDomain {
    CustomDomain::parse(text, &[]).unwrap()
}

fn at(names: &[&str], addresses: &[&str]) -> Resolved {
    Resolved {
        aliases: names.iter().map(|n| (*n).to_owned()).collect(),
        addresses: addresses.iter().map(|a| address(a)).collect(),
    }
}

struct World {
    resolver: MemoryResolver,
    probe: MemoryCertificates,
    reached: BTreeSet<IpAddr>,
}

impl World {
    fn new() -> Self {
        Self {
            resolver: MemoryResolver::default(),
            probe: MemoryCertificates::default(),
            reached: BTreeSet::from([address("95.217.0.10")]),
        }
    }

    fn check(&self, name: &str, private_published: bool) -> DomainStatus {
        let checks = DomainChecks { resolver: &self.resolver, probe: &self.probe, private_published };
        block_on(checks.check(&domain(name), HOST, &self.reached))
    }
}

#[test]
fn a_domain_with_no_record_waits_for_the_one_shown() {
    let world = World::new();
    assert_eq!(world.check("www.shop.com", false), DomainStatus::Waiting);
    assert!(world.probe.asked().is_empty(), "nothing to connect to");
}

#[test]
fn a_domain_still_at_vercel_says_so_and_is_never_connected_to() {
    let world = World::new();
    world.resolver.answer("www.shop.com", at(&["cname.vercel-dns.com"], &["76.76.21.98"]));
    assert_eq!(
        world.check("www.shop.com", false),
        DomainStatus::Elsewhere { at: "Vercel (cname.vercel-dns.com)".to_owned() }
    );
    assert!(world.probe.asked().is_empty());
}

#[test]
fn a_domain_pointed_at_production_waits_for_its_certificate_then_is_live() {
    let world = World::new();
    world.resolver.answer("www.shop.com", at(&[HOST], &["95.217.0.10"]));
    assert_eq!(
        world.check("www.shop.com", false),
        DomainStatus::Certificate { why: "nothing answered HTTPS at 95.217.0.10".to_owned() }
    );
    world.probe.serve(address("95.217.0.10"), &["www.shop.com"]);
    assert_eq!(world.check("www.shop.com", false), DomainStatus::Live);
    assert_eq!(world.probe.asked().last(), Some(&("www.shop.com".to_owned(), address("95.217.0.10"))));
}

#[test]
fn a_domain_whose_certificate_is_for_another_name_is_not_live() {
    let world = World::new();
    world.resolver.answer("shop.com", at(&[], &["95.217.0.10"]));
    world.probe.serve(address("95.217.0.10"), &["www.shop.com"]);
    assert!(
        matches!(world.check("shop.com", false), DomainStatus::Certificate { why } if why.contains("www.shop.com"))
    );
}

#[test]
fn a_name_no_authority_issues_for_is_live_over_http_without_asking_https() {
    let world = World::new();
    world.resolver.answer("www.shop.example", at(&[HOST], &["95.217.0.10"]));
    assert_eq!(world.check("www.shop.example", false), DomainStatus::Http);
    assert!(world.probe.asked().is_empty());
}

#[test]
fn a_domain_dns_gives_no_answer_for_is_unchecked_and_says_why() {
    let world = World::new();
    world.resolver.fail("www.shop.com", "the resolver at 127.0.0.53:53 did not answer within 2 seconds");
    assert_eq!(
        world.check("www.shop.com", false),
        DomainStatus::Unchecked {
            why: "the resolver at 127.0.0.53:53 did not answer within 2 seconds".to_owned()
        }
    );
}

/// The attack: a domain's owner points it at an address inside the control plane's network, hoping the check
/// connects there. Only production's own addresses are ever asked, so it is named, not reached.
#[test]
fn never_connects_to_an_address_the_domains_owner_chose() {
    let world = World::new();
    world.resolver.answer("www.shop.com", at(&[], &["10.0.0.7", "169.254.169.254"]));
    assert_eq!(
        world.check("www.shop.com", true),
        DomainStatus::Elsewhere { at: "10.0.0.7, 169.254.169.254".to_owned() }
    );
    assert!(world.probe.asked().is_empty());
}

#[test]
fn asks_a_private_address_of_productions_only_where_the_operator_publishes_private_addresses() {
    let mut world = World::new();
    world.reached = BTreeSet::from([address("10.0.0.5")]);
    world.resolver.answer("www.shop.com", at(&[HOST], &["10.0.0.5"]));
    world.probe.serve(address("10.0.0.5"), &["www.shop.com"]);
    assert!(matches!(
        world.check("www.shop.com", false),
        DomainStatus::Certificate { why } if why.contains("private address")
    ));
    assert!(world.probe.asked().is_empty());
    assert_eq!(world.check("www.shop.com", true), DomainStatus::Live);
}

#[test]
fn a_domain_pointed_at_production_before_it_runs_anywhere_says_so() {
    let mut world = World::new();
    world.reached = BTreeSet::new();
    world.resolver.answer("www.shop.com", at(&[HOST], &[]));
    assert_eq!(
        world.check("www.shop.com", false),
        DomainStatus::Certificate { why: "production runs on no server yet".to_owned() }
    );
}

#[test]
fn a_domain_through_cloudflare_says_so_and_asks_production_for_its_certificate_never_cloudflare() {
    let world = World::new();
    world.resolver.answer("www.shop.com", at(&[], &["104.21.48.1", "2606:4700:3030::6815:3001"]));
    assert_eq!(
        world.check("www.shop.com", false),
        DomainStatus::Cloudflare { why: Some("nothing answered HTTPS at 95.217.0.10".to_owned()) }
    );
    world.probe.serve(address("95.217.0.10"), &["www.shop.com"]);
    assert_eq!(world.check("www.shop.com", false), DomainStatus::Cloudflare { why: None });
    assert!(
        world.probe.asked().iter().all(|(_, at)| *at == address("95.217.0.10")),
        "only production's own address is asked: {:?}",
        world.probe.asked()
    );
}

#[test]
fn a_test_name_through_cloudflare_has_no_certificate_to_ask_for() {
    let world = World::new();
    world.resolver.answer("www.shop.example", at(&[], &["104.21.48.1"]));
    assert_eq!(
        world.check("www.shop.example", false),
        DomainStatus::Cloudflare {
            why: Some("no public authority issues certificates for its name".to_owned())
        }
    );
    assert!(world.probe.asked().is_empty());
}
