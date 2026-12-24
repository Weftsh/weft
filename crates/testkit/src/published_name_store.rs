//! The `PublishedNameStore` contract: `weft_testkit::published_name_store_contract!((store, guard))`.

use weft_domain::TeamId;
use weft_ports::{PublishedName, PublishedNameStore};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// `name`, of the team `of`, published at `addresses`.
pub fn published(name: &str, of: &str, addresses: &[&str]) -> PublishedName {
    let addresses = addresses.iter().map(|address| address.parse().unwrap()).collect();
    PublishedName { name: name.to_owned(), team: team(of), addresses }
}

pub async fn keeps_each_name_with_every_address_and_lists_a_teams_own(store: &impl PublishedNameStore) {
    assert!(store.published_names().await.unwrap().is_empty(), "a new store keeps nothing");
    let blog = published("blog.weft.app", "team_b", &["95.217.0.9"]);
    let docs = published("docs.weft.app", "team_a", &["2001:db8::1", "95.217.0.2", "95.217.0.1"]);
    let shop = published("shop.weft.app", "team_a", &["95.217.0.1"]);
    store.record_published(&[shop.clone(), blog.clone(), docs.clone()], &[]).await.unwrap();
    assert_eq!(store.published_names().await.unwrap(), [blog.clone(), docs.clone(), shop.clone()]);
    assert_eq!(store.published_names_of(&team("team_a")).await.unwrap(), [docs, shop]);
    assert_eq!(store.published_names_of(&team("team_b")).await.unwrap(), [blog]);
    assert_eq!(store.published_names_of(&team("team_c")).await.unwrap(), []);
}

pub async fn puts_a_name_recorded_again_in_place_of_what_it_was(store: &impl PublishedNameStore) {
    let blog = published("blog.weft.app", "team_a", &["95.217.0.1"]);
    let shop = published("shop.weft.app", "team_a", &["95.217.0.1", "95.217.0.2"]);
    store.record_published(&[blog.clone(), shop], &[]).await.unwrap();
    let moved = published("shop.weft.app", "team_a", &["95.217.0.3"]);
    store.record_published(std::slice::from_ref(&moved), &[]).await.unwrap();
    assert_eq!(store.published_names().await.unwrap(), [blog, moved]);
}

/// One team's record is never written or forgotten by another's, even of the same name.
pub async fn holds_each_name_to_its_team(store: &impl PublishedNameStore) {
    let ours = published("shop.weft.app", "team_a", &["95.217.0.1"]);
    let theirs = published("shop.weft.app", "team_b", &["95.217.0.4"]);
    store.record_published(&[theirs.clone(), ours.clone()], &[]).await.unwrap();
    assert_eq!(store.published_names().await.unwrap(), [ours.clone(), theirs.clone()]);
    store.record_published(&[], &[(team("team_c"), ours.name.clone())]).await.unwrap();
    store.record_published(&[], &[(team("team_a"), ours.name)]).await.unwrap();
    assert_eq!(store.published_names().await.unwrap(), [theirs]);
}

pub async fn forgets_what_is_gone_and_leaves_the_rest(store: &impl PublishedNameStore) {
    let (blog, shop) = (
        published("blog.weft.app", "team_a", &["95.217.0.1"]),
        published("shop.weft.app", "team_a", &["95.217.0.1"]),
    );
    store.record_published(&[blog, shop.clone()], &[]).await.unwrap();
    let docs = published("docs.weft.app", "team_a", &["95.217.0.2"]);
    let gone = ["blog.weft.app", "never.weft.app"].map(|name| (team("team_a"), name.to_owned()));
    store.record_published(std::slice::from_ref(&docs), &gone).await.unwrap();
    assert_eq!(store.published_names().await.unwrap(), [docs, shop]);
}

#[macro_export]
macro_rules! published_name_store_contract {
    (async $make:expr, $run:path) => {
        mod published_name_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(published_name_store; async $make, $run;
                keeps_each_name_with_every_address_and_lists_a_teams_own,
                puts_a_name_recorded_again_in_place_of_what_it_was,
                holds_each_name_to_its_team,
                forgets_what_is_gone_and_leaves_the_rest);
        }
    };
    ($make:expr) => {
        mod published_name_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(published_name_store; sync $make;
                keeps_each_name_with_every_address_and_lists_a_teams_own,
                puts_a_name_recorded_again_in_place_of_what_it_was,
                holds_each_name_to_its_team,
                forgets_what_is_gone_and_leaves_the_rest);
        }
    };
}
