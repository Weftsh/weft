//! The `Dns` contract: `weft_testkit::dns_contract!((domain, guard))`, where `domain` is a [`Domain`]: a publisher, and
//! one of Weft's domains it publishes under that holds nothing of Weft's yet. A stand-in's is `Domain::stand_in(dns)`,
//! `weft.test`; a real zone's is one of the run's own under it (decision 0125). Every case removes what it published
//! before it ends.
//!
//! And [`a_pass_finishes_what_a_change_cut_off_left`], which every adapter over a provider's API runs with a stand-in
//! told to go down part way: no real provider can be.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_domain::{OurDomains, Zone, zone_changes};
use weft_ports::{Dns, DnsError};

/// A publisher, and the domain of Weft's its cases put names under.
pub struct Domain<D> {
    pub dns: D,
    /// Lowercase, with no dot at either end.
    pub name: String,
}

impl<D: Dns> Domain<D> {
    pub fn new(dns: D, name: &str) -> Self {
        Self { dns, name: name.to_owned() }
    }

    /// The domain the stand-ins and the fake publish under.
    pub fn stand_in(dns: D) -> Self {
        Self::new(dns, "weft.test")
    }

    /// The name `label` under the domain.
    pub fn under(&self, label: &str) -> String {
        format!("{label}.{}", self.name)
    }

    /// Removes every name and challenge value published under the domain, and says what is still there.
    pub async fn clean(&self) -> Vec<String> {
        let mut left = Vec::new();
        match self.dns.published().await {
            Ok(names) => {
                for (name, _) in names {
                    if let Err(said) = self.dns.publish(&name, &BTreeSet::new()).await {
                        left.push(format!("{name}: {said:?}"));
                    }
                }
            }
            Err(said) => {
                left.push(format!("any name under {}: they could not be listed ({said:?})", self.name));
            }
        }
        match self.dns.challenges().await {
            Ok(challenges) => {
                for (name, value) in challenges
                    .into_iter()
                    .flat_map(|(name, values)| values.into_iter().map(move |v| (name.clone(), v)))
                {
                    if let Err(said) = self.dns.remove_challenge(&name, &value).await {
                        left.push(format!("{name} {value}: {said:?}"));
                    }
                }
            }
            Err(said) => {
                left.push(format!("any challenge under {}: they could not be listed ({said:?})", self.name));
            }
        }
        left
    }

    /// The challenge name a wildcard for the domain is proved at, and one for an app's name under it.
    fn challenge_names(&self) -> (String, String) {
        (self.under("_acme-challenge"), format!("_acme-challenge.{}", self.under("shop")))
    }
}

impl<D> std::fmt::Debug for Domain<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Domain").field("name", &self.name).finish_non_exhaustive()
    }
}

/// Drives a future to its end where the adapter can run (on a Tokio runtime, say).
pub type Runs = fn(std::pin::Pin<Box<dyn std::future::Future<Output = Vec<String>> + Send>>) -> Vec<String>;

/// The guard of a case in a real zone (decision 0125): what the case published under its domain is removed when it
/// ends, however it ended, and what could not be is named in the log. The adapter lists and changes nothing but
/// what is under the domain it was given, so nothing else in the zone is touched.
pub struct Leftovers<D: Dns + Clone + 'static> {
    domain: Domain<D>,
    run: Runs,
}

impl<D: Dns + Clone + 'static> Leftovers<D> {
    pub fn new(domain: &Domain<D>, run: Runs) -> Self {
        Self { domain: Domain::new(domain.dns.clone(), &domain.name), run }
    }
}

impl<D: Dns + Clone + 'static> std::fmt::Debug for Leftovers<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Leftovers").field("domain", &self.domain).finish_non_exhaustive()
    }
}

impl<D: Dns + Clone + 'static> Drop for Leftovers<D> {
    fn drop(&mut self) {
        let (domain, run) = (Domain::new(self.domain.dns.clone(), &self.domain.name), self.run);
        let name = domain.name.clone();
        let swept = std::thread::spawn(move || run(Box::pin(async move { domain.clean().await })));
        match swept.join() {
            Ok(left) if left.is_empty() => {}
            Ok(left) => eprintln!("LEFT IN THE ZONE, remove by hand: {left:?}"),
            Err(_) => eprintln!("LEFT IN THE ZONE, perhaps: look for records under {name}"),
        }
    }
}

/// Ends a case: nothing it published is left.
async fn cleaned(domain: &Domain<impl Dns>) {
    let left = domain.clean().await;
    assert!(left.is_empty(), "left under {}: {left:?}", domain.name);
    assert!(names(domain).await.is_empty() && challenges(domain).await.is_empty());
}

fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

/// What is published, as (name, addresses) pairs in name order.
async fn names(domain: &Domain<impl Dns>) -> Vec<(String, BTreeSet<IpAddr>)> {
    domain.dns.published().await.unwrap().into_iter().collect()
}

pub async fn publishes_a_name_at_its_addresses_of_both_kinds(domain: &Domain<impl Dns>) {
    let (dns, shop) = (&domain.dns, domain.under("shop"));
    assert!(names(domain).await.is_empty(), "a new publisher has nothing of ours");
    dns.publish(&shop, &at(&["198.51.100.7", "2001:db8::7"])).await.unwrap();
    assert_eq!(names(domain).await, [(shop, at(&["198.51.100.7", "2001:db8::7"]))]);
    cleaned(domain).await;
}

pub async fn points_a_name_at_exactly_what_it_is_given_next(domain: &Domain<impl Dns>) {
    let (dns, shop) = (&domain.dns, domain.under("shop"));
    dns.publish(&shop, &at(&["198.51.100.7", "198.51.100.8"])).await.unwrap();
    dns.publish(&shop, &at(&["198.51.100.8", "2001:db8::9"])).await.unwrap();
    assert_eq!(names(domain).await, [(shop, at(&["198.51.100.8", "2001:db8::9"]))]);
    cleaned(domain).await;
}

pub async fn removes_a_name_given_no_addresses_and_leaves_the_others(domain: &Domain<impl Dns>) {
    let (dns, shop, main) = (&domain.dns, domain.under("shop"), domain.under("main--shop"));
    dns.publish(&shop, &at(&["198.51.100.7"])).await.unwrap();
    dns.publish(&main, &at(&["198.51.100.7"])).await.unwrap();
    dns.publish(&shop, &BTreeSet::new()).await.unwrap();
    assert_eq!(names(domain).await, [(main, at(&["198.51.100.7"]))]);
    cleaned(domain).await;
}

pub async fn takes_the_same_change_twice_and_a_removal_of_nothing(domain: &Domain<impl Dns>) {
    let (dns, shop) = (&domain.dns, domain.under("shop"));
    dns.publish(&shop, &at(&["198.51.100.7"])).await.unwrap();
    dns.publish(&shop, &at(&["198.51.100.7"])).await.unwrap();
    dns.publish(&domain.under("never--shop"), &BTreeSet::new()).await.unwrap();
    assert_eq!(names(domain).await, [(shop, at(&["198.51.100.7"]))]);
    cleaned(domain).await;
}

/// What every pass of the names loop does with one publisher: what is published read, then what differs changed.
async fn pass(domain: &Domain<impl Dns>, wanted: &Zone) {
    let ours = OurDomains { platform: &domain.name, previews: &domain.name };
    let published = domain.dns.published().await.unwrap();
    for change in zone_changes(&published, wanted, ours) {
        domain.dns.publish(&change.name, &change.addresses).await.unwrap();
    }
}

/// Whichever write of a change is the last to reach the provider, the next pass makes the name what is wanted by then,
/// and a name wanted no more leaves nothing behind (`specs/tla/NamesMC.must-fail-address-first.cfg`). `writes_left`
/// takes the provider down after that many more writes, or brings it back with none; `held` counts the records at the
/// name `shop` under the domain, Weft's marks with them.
pub async fn a_pass_finishes_what_a_change_cut_off_left(
    domain: &Domain<impl Dns>,
    writes_left: impl Fn(Option<usize>),
    held: impl Fn() -> usize,
) {
    let (nowhere, here, there) =
        (BTreeSet::new(), at(&["198.51.100.7", "2001:db8::7"]), at(&["198.51.100.8", "2001:db8::7"]));
    let shop = domain.under("shop");
    let zone = |at: &BTreeSet<IpAddr>| -> Zone {
        [(shop.clone(), at.clone())].into_iter().filter(|(_, at)| !at.is_empty()).collect()
    };
    for (from, to) in [(&nowhere, &here), (&here, &there), (&here, &nowhere)] {
        for wanted_by_then in [to, &nowhere, &there] {
            for writes in 0.. {
                pass(domain, &zone(from)).await;
                writes_left(Some(writes));
                let done = domain.dns.publish(&shop, to).await;
                writes_left(None);
                let said = format!("{from:?} to {to:?} cut off after {writes} writes ({done:?})");
                pass(domain, &zone(wanted_by_then)).await;
                assert_eq!(names(domain).await, Vec::from_iter(zone(wanted_by_then)), "{said}");
                pass(domain, &Zone::new()).await;
                assert_eq!(held(), 0, "{said}, then wanted at {wanted_by_then:?} and then nowhere");
                if done.is_ok() {
                    break;
                }
            }
        }
    }
}

/// A challenge's value: 43 characters of base64url, a digest's length.
fn value(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

/// The challenges published, as (name, values) pairs in name order.
async fn challenges(domain: &Domain<impl Dns>) -> Vec<(String, BTreeSet<String>)> {
    domain.dns.challenges().await.unwrap().into_iter().collect()
}

fn values(name: &str, values: &[&String]) -> (String, BTreeSet<String>) {
    (name.to_owned(), values.iter().map(|v| (*v).clone()).collect())
}

pub async fn publishes_challenge_values_side_by_side_apart_from_the_names_of_apps(domain: &Domain<impl Dns>) {
    let (dns, (proved, shop)) = (&domain.dns, domain.challenge_names());
    assert!(challenges(domain).await.is_empty(), "a new publisher has no challenge of ours");
    let (a, b, c) = (value('a'), value('b'), value('c'));
    dns.publish(&domain.under("shop"), &at(&["198.51.100.7"])).await.unwrap();
    dns.add_challenge(&proved, &a).await.unwrap();
    dns.add_challenge(&proved, &b).await.unwrap();
    dns.add_challenge(&shop, &c).await.unwrap();
    let mut both = vec![values(&shop, &[&c]), values(&proved, &[&a, &b])];
    both.sort();
    assert_eq!(challenges(domain).await, both, "in name order");
    let apps = [(domain.under("shop"), at(&["198.51.100.7"]))];
    assert_eq!(names(domain).await, apps, "a challenge is not the name of an app");
    cleaned(domain).await;
}

pub async fn removes_one_challenge_value_and_leaves_the_others(domain: &Domain<impl Dns>) {
    let (dns, (proved, _)) = (&domain.dns, domain.challenge_names());
    let (a, b) = (value('a'), value('b'));
    dns.add_challenge(&proved, &a).await.unwrap();
    dns.add_challenge(&proved, &b).await.unwrap();
    dns.remove_challenge(&proved, &a).await.unwrap();
    assert_eq!(challenges(domain).await, [values(&proved, &[&b])]);
    dns.remove_challenge(&proved, &b).await.unwrap();
    assert!(challenges(domain).await.is_empty(), "a name with no value left is gone");
    cleaned(domain).await;
}

pub async fn takes_the_same_challenge_value_twice_and_a_removal_of_nothing(domain: &Domain<impl Dns>) {
    let (dns, (proved, shop)) = (&domain.dns, domain.challenge_names());
    let a = value('a');
    dns.add_challenge(&proved, &a).await.unwrap();
    dns.add_challenge(&proved, &a).await.unwrap();
    dns.remove_challenge(&proved, &value('c')).await.unwrap();
    dns.remove_challenge(&shop, &a).await.unwrap();
    assert_eq!(challenges(domain).await, [values(&proved, &[&a])]);
    cleaned(domain).await;
}

pub async fn refuses_a_name_or_a_value_no_challenge_has(domain: &Domain<impl Dns>) {
    let (dns, (proved, _)) = (&domain.dns, domain.challenge_names());
    let (digest, shop, capital) = (value('a'), domain.under("shop"), domain.under("_acme-challenge.Shop"));
    let not_challenges = [
        (shop.as_str(), digest.as_str()),
        (capital.as_str(), digest.as_str()),
        (proved.as_str(), "not a digest"),
        (proved.as_str(), "\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\""),
    ];
    for (name, value) in not_challenges {
        let added = dns.add_challenge(name, value).await;
        assert!(matches!(added, Err(DnsError::Refused(_))), "adding {name} {value}: {added:?}");
        let removed = dns.remove_challenge(name, value).await;
        assert!(matches!(removed, Err(DnsError::Refused(_))), "removing {name} {value}: {removed:?}");
    }
    assert!(challenges(domain).await.is_empty(), "no refused value was published");
    assert!(names(domain).await.is_empty(), "no refused name was published");
}

#[macro_export]
macro_rules! dns_contract {
    (async $make:expr, $run:path) => {
        mod dns_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(dns; async $make, $run; publishes_a_name_at_its_addresses_of_both_kinds,
                points_a_name_at_exactly_what_it_is_given_next,
                removes_a_name_given_no_addresses_and_leaves_the_others,
                takes_the_same_change_twice_and_a_removal_of_nothing,
                publishes_challenge_values_side_by_side_apart_from_the_names_of_apps,
                removes_one_challenge_value_and_leaves_the_others,
                takes_the_same_challenge_value_twice_and_a_removal_of_nothing,
                refuses_a_name_or_a_value_no_challenge_has);
        }
    };
    ($make:expr) => {
        mod dns_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(dns; sync $make; publishes_a_name_at_its_addresses_of_both_kinds,
                points_a_name_at_exactly_what_it_is_given_next,
                removes_a_name_given_no_addresses_and_leaves_the_others,
                takes_the_same_change_twice_and_a_removal_of_nothing,
                publishes_challenge_values_side_by_side_apart_from_the_names_of_apps,
                removes_one_challenge_value_and_leaves_the_others,
                takes_the_same_challenge_value_twice_and_a_removal_of_nothing,
                refuses_a_name_or_a_value_no_challenge_has);
        }
    };
}
