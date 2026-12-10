//! The `NetworkStore` contract: `weft_testkit::network_store_contract!((store, guard))`.

use std::collections::BTreeSet;

use weft_domain::network::{MAX_NETWORKS, MAX_PROJECTS, Network, NetworkChange, NetworkError, NetworkName};
use weft_domain::{ProjectId, TeamId};
use weft_ports::{NetworkStore, NetworkStoreError};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn name(name: &str) -> NetworkName {
    NetworkName::parse(name).unwrap()
}

fn projects(ids: &[&str]) -> BTreeSet<ProjectId> {
    ids.iter().map(|id| ProjectId::parse(id).unwrap()).collect()
}

pub fn network(team_id: &str, network: &str) -> Network {
    Network::new(team(team_id), name(network))
}

pub async fn keeps_each_teams_networks_apart_by_name(store: &impl NetworkStore) {
    store.create(network("team_a", "shop")).await.unwrap();
    store.create(network("team_a", "back-office")).await.unwrap();
    store.create(network("team_b", "shop")).await.unwrap();
    let names: Vec<String> =
        store.of_team(&team("team_a")).await.unwrap().iter().map(|n| n.name.to_string()).collect();
    assert_eq!(names, ["back-office", "shop"], "a team's own, by name");
    assert_eq!(store.find(&team("team_a"), &name("shop")).await.unwrap(), Some(network("team_a", "shop")));
    assert_eq!(store.find(&team("team_c"), &name("shop")).await.unwrap(), None);
    assert!(store.of_team(&team("team_c")).await.unwrap().is_empty());
}

pub async fn refuses_a_name_the_team_has_and_a_network_past_its_limit(store: &impl NetworkStore) {
    store.create(network("team_a", "shop")).await.unwrap();
    assert_eq!(
        store.create(network("team_a", "shop")).await,
        Err(NetworkStoreError::NameTaken(name("shop")))
    );
    for n in 1..MAX_NETWORKS {
        store.create(network("team_a", &format!("net-{n}"))).await.unwrap();
    }
    assert_eq!(store.create(network("team_a", "one-more")).await, Err(NetworkStoreError::TooMany));
    assert_eq!(store.of_team(&team("team_a")).await.unwrap().len(), MAX_NETWORKS);
    store.create(network("team_b", "one-more")).await.unwrap();
}

pub async fn changes_a_network_as_it_is_held(store: &impl NetworkStore) {
    store.create(network("team_a", "shop")).await.unwrap();
    let (team_a, shop) = (team("team_a"), name("shop"));
    let add = |ids: &[&str]| NetworkChange::Add(projects(ids));
    store.change(&team_a, &shop, add(&["prj_web", "prj_api"])).await.unwrap();
    let changed = store.change(&team_a, &shop, add(&["prj_admin"])).await.unwrap().unwrap();
    assert_eq!(
        changed.projects,
        projects(&["prj_admin", "prj_api", "prj_web"]),
        "the second adds to the first"
    );
    let changed =
        store.change(&team_a, &shop, NetworkChange::PreviewsReachProduction(true)).await.unwrap().unwrap();
    assert!(changed.previews_reach_production);
    let changed = store
        .change(&team_a, &shop, NetworkChange::Remove(ProjectId::parse("prj_admin").unwrap()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(changed.projects, projects(&["prj_api", "prj_web"]));
    assert_eq!(store.find(&team_a, &shop).await.unwrap(), Some(changed.clone()), "kept as answered");
    let many: Vec<String> = (0..MAX_PROJECTS).map(|n| format!("prj_{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(
        store.change(&team_a, &shop, add(&many)).await,
        Err(NetworkStoreError::Refused(NetworkError::TooManyProjects))
    );
    assert_eq!(store.find(&team_a, &shop).await.unwrap(), Some(changed), "left as it was");
    assert_eq!(store.change(&team("team_b"), &shop, add(&["prj_x"])).await.unwrap(), None);
    assert_eq!(store.change(&team_a, &name("other"), add(&["prj_x"])).await.unwrap(), None);
}

pub async fn deletes_only_the_teams_own_network(store: &impl NetworkStore) {
    store.create(network("team_a", "shop")).await.unwrap();
    store.create(network("team_b", "shop")).await.unwrap();
    store.change(&team("team_a"), &name("shop"), NetworkChange::Add(projects(&["prj_web"]))).await.unwrap();
    assert!(store.delete(&team("team_a"), &name("shop")).await.unwrap());
    assert!(!store.delete(&team("team_a"), &name("shop")).await.unwrap());
    assert_eq!(store.find(&team("team_a"), &name("shop")).await.unwrap(), None);
    assert!(store.find(&team("team_b"), &name("shop")).await.unwrap().is_some());
    store.create(network("team_a", "shop")).await.unwrap();
    assert!(
        store.find(&team("team_a"), &name("shop")).await.unwrap().unwrap().projects.is_empty(),
        "a network made again holds nothing of the one deleted"
    );
}

#[macro_export]
macro_rules! network_store_contract {
    (async $make:expr, $run:path) => {
        mod network_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(network_store; async $make, $run;
                keeps_each_teams_networks_apart_by_name,
                refuses_a_name_the_team_has_and_a_network_past_its_limit,
                changes_a_network_as_it_is_held, deletes_only_the_teams_own_network);
        }
    };
    ($make:expr) => {
        mod network_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(network_store; sync $make;
                keeps_each_teams_networks_apart_by_name,
                refuses_a_name_the_team_has_and_a_network_past_its_limit,
                changes_a_network_as_it_is_held, deletes_only_the_teams_own_network);
        }
    };
}
