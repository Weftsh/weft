//! The `Dns` contract: `weft_testkit::dns_contract!((dns, guard))`, for a publisher with nothing of Weft's
//! published yet, whose zone takes names under `weft.test`.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_ports::{Dns, DnsError};

/// The challenge name a wildcard for `*.weft.test` is proved at.
const PROVED: &str = "_acme-challenge.weft.test";
const SHOP: &str = "_acme-challenge.shop.weft.test";

fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

/// What is published, as (name, addresses) pairs in name order.
async fn names(dns: &impl Dns) -> Vec<(String, BTreeSet<IpAddr>)> {
    dns.published().await.unwrap().into_iter().collect()
}

pub async fn publishes_a_name_at_its_addresses_of_both_kinds(dns: &impl Dns) {
    assert!(names(dns).await.is_empty(), "a new publisher has nothing of ours");
    dns.publish("shop.weft.test", &at(&["198.51.100.7", "2001:db8::7"])).await.unwrap();
    assert_eq!(names(dns).await, [("shop.weft.test".to_owned(), at(&["198.51.100.7", "2001:db8::7"]))]);
}

pub async fn points_a_name_at_exactly_what_it_is_given_next(dns: &impl Dns) {
    dns.publish("shop.weft.test", &at(&["198.51.100.7", "198.51.100.8"])).await.unwrap();
    dns.publish("shop.weft.test", &at(&["198.51.100.8", "2001:db8::9"])).await.unwrap();
    assert_eq!(names(dns).await, [("shop.weft.test".to_owned(), at(&["198.51.100.8", "2001:db8::9"]))]);
}

pub async fn removes_a_name_given_no_addresses_and_leaves_the_others(dns: &impl Dns) {
    dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
    dns.publish("main--shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
    dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
    assert_eq!(names(dns).await, [("main--shop.weft.test".to_owned(), at(&["198.51.100.7"]))]);
}

pub async fn takes_the_same_change_twice_and_a_removal_of_nothing(dns: &impl Dns) {
    dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
    dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
    dns.publish("never--shop.weft.test", &BTreeSet::new()).await.unwrap();
    assert_eq!(names(dns).await, [("shop.weft.test".to_owned(), at(&["198.51.100.7"]))]);
}

/// A challenge's value: 43 characters of base64url, a digest's length.
fn value(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

/// The challenges published, as (name, values) pairs in name order.
async fn challenges(dns: &impl Dns) -> Vec<(String, BTreeSet<String>)> {
    dns.challenges().await.unwrap().into_iter().collect()
}

fn values(name: &str, values: &[&String]) -> (String, BTreeSet<String>) {
    (name.to_owned(), values.iter().map(|v| (*v).clone()).collect())
}

pub async fn publishes_challenge_values_side_by_side_apart_from_the_names_of_apps(dns: &impl Dns) {
    assert!(challenges(dns).await.is_empty(), "a new publisher has no challenge of ours");
    let (a, b, c) = (value('a'), value('b'), value('c'));
    dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
    dns.add_challenge(PROVED, &a).await.unwrap();
    dns.add_challenge(PROVED, &b).await.unwrap();
    dns.add_challenge(SHOP, &c).await.unwrap();
    assert_eq!(challenges(dns).await, [values(SHOP, &[&c]), values(PROVED, &[&a, &b])]);
    assert_eq!(
        names(dns).await,
        [("shop.weft.test".to_owned(), at(&["198.51.100.7"]))],
        "a challenge is not the name of an app"
    );
}

pub async fn removes_one_challenge_value_and_leaves_the_others(dns: &impl Dns) {
    let (a, b) = (value('a'), value('b'));
    dns.add_challenge(PROVED, &a).await.unwrap();
    dns.add_challenge(PROVED, &b).await.unwrap();
    dns.remove_challenge(PROVED, &a).await.unwrap();
    assert_eq!(challenges(dns).await, [values(PROVED, &[&b])]);
    dns.remove_challenge(PROVED, &b).await.unwrap();
    assert!(challenges(dns).await.is_empty(), "a name with no value left is gone");
}

pub async fn takes_the_same_challenge_value_twice_and_a_removal_of_nothing(dns: &impl Dns) {
    let a = value('a');
    dns.add_challenge(PROVED, &a).await.unwrap();
    dns.add_challenge(PROVED, &a).await.unwrap();
    dns.remove_challenge(PROVED, &value('c')).await.unwrap();
    dns.remove_challenge(SHOP, &a).await.unwrap();
    assert_eq!(challenges(dns).await, [values(PROVED, &[&a])]);
}

pub async fn refuses_a_name_or_a_value_no_challenge_has(dns: &impl Dns) {
    let digest = value('a');
    let not_challenges = [
        ("shop.weft.test", digest.as_str()),
        ("_acme-challenge.Shop.weft.test", digest.as_str()),
        (PROVED, "not a digest"),
        (PROVED, "\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\""),
    ];
    for (name, value) in not_challenges {
        let added = dns.add_challenge(name, value).await;
        assert!(matches!(added, Err(DnsError::Refused(_))), "adding {name} {value}: {added:?}");
        let removed = dns.remove_challenge(name, value).await;
        assert!(matches!(removed, Err(DnsError::Refused(_))), "removing {name} {value}: {removed:?}");
    }
    assert!(challenges(dns).await.is_empty());
    assert!(names(dns).await.is_empty());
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
