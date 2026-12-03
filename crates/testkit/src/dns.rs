//! The `Dns` contract: `weft_testkit::dns_contract!((dns, guard))`, for a publisher with nothing of Weft's
//! published yet, whose zone takes names under `weft.test`.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_ports::Dns;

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

#[macro_export]
macro_rules! dns_contract {
    (async $make:expr, $run:path) => {
        mod dns_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(dns; async $make, $run; publishes_a_name_at_its_addresses_of_both_kinds,
                points_a_name_at_exactly_what_it_is_given_next,
                removes_a_name_given_no_addresses_and_leaves_the_others,
                takes_the_same_change_twice_and_a_removal_of_nothing);
        }
    };
    ($make:expr) => {
        mod dns_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(dns; sync $make; publishes_a_name_at_its_addresses_of_both_kinds,
                points_a_name_at_exactly_what_it_is_given_next,
                removes_a_name_given_no_addresses_and_leaves_the_others,
                takes_the_same_change_twice_and_a_removal_of_nothing);
        }
    };
}
