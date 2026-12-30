//! The `MarketplaceStore` contract for links, and the variables they write in a project's own:
//! `weft_testkit::marketplace_links_contract!(((services, variables, projects), guard))`, the three over one database.

use std::collections::BTreeSet;

use weft_domain::marketplace::MarketplaceLink;
use weft_domain::{EnvTarget, ProjectId, ServiceId};
use weft_ports::{
    Deletes, EnvStore, MarketplaceStore, MarketplaceStoreError, NewLink, ProjectStore, StoredEnv,
};

use crate::env_store::stored;
use crate::marketplace_store::{name, service, team};
use crate::project_store::project;

const URL: &str = "DATABASE_URL";

pub(crate) fn prj(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

pub(crate) fn only(target: EnvTarget) -> BTreeSet<EnvTarget> {
    BTreeSet::from([target])
}

fn both() -> BTreeSet<EnvTarget> {
    EnvTarget::ALL.into_iter().collect()
}

/// What the service `id` writes in `prj_shop` when it is linked for `targets`: its URL, sealed as `sealed`.
pub(crate) fn link(id: &str, targets: BTreeSet<EnvTarget>, sealed: &[u8]) -> NewLink {
    let service = Some(ServiceId::parse(id).unwrap());
    let url = |target: &EnvTarget| StoredEnv { service: service.clone(), ..stored(URL, *target, sealed, 1) };
    let variables = targets.iter().map(url).collect();
    NewLink { project: prj("prj_shop"), targets, variables }
}

/// Each of the project's values: its environment, what it is sealed as, and the service that wrote it.
pub(crate) async fn values(env: &impl EnvStore) -> Vec<(EnvTarget, Vec<u8>, Option<String>)> {
    let held = env.list(&prj("prj_shop")).await.unwrap();
    held.into_iter()
        .map(|value| (value.target, value.sealed, value.service.map(|id| id.to_string())))
        .collect()
}

/// `team_a`'s `shop-db` (`svc_a`) and `other-db` (`svc_b`), and its project `prj_shop`.
async fn begin(services: &impl MarketplaceStore, projects: &impl ProjectStore) {
    services.create(service("team_a", "shop-db", "svc_a")).await.unwrap();
    services.create(service("team_a", "other-db", "svc_b")).await.unwrap();
    projects.create(project("prj_shop", "team_a", "shop")).await.unwrap();
}

pub async fn a_link_writes_its_variables_and_an_unlink_takes_them_away(
    (services, env, projects): &(impl MarketplaceStore, impl EnvStore, impl ProjectStore),
) {
    begin(services, projects).await;
    let (team, db) = (team("team_a"), name("shop-db"));
    let linked = services.link(&team, &db, link("svc_a", both(), b"url")).await.unwrap().unwrap();
    assert_eq!(linked.changed, both());
    assert_eq!(linked.service.links.len(), 2);
    assert_eq!(services.find(&team, &db).await.unwrap(), Some(linked.service));
    let wrote = |target| (target, b"url".to_vec(), Some("svc_a".to_owned()));
    assert_eq!(values(env).await, [wrote(EnvTarget::Production), wrote(EnvTarget::Preview)]);

    let preview = only(EnvTarget::Preview);
    let left = services.unlink(&team, &db, &prj("prj_shop"), &preview).await.unwrap().unwrap();
    assert_eq!(left.changed, preview);
    let production = MarketplaceLink { project: prj("prj_shop"), target: EnvTarget::Production };
    assert_eq!(left.service.links, BTreeSet::from([production.clone()]));
    assert_eq!(values(env).await, [wrote(EnvTarget::Production)]);

    assert_eq!(services.delete(&team, &db, Deletes::Any).await.unwrap(), Some(BTreeSet::from([production])));
    assert_eq!(values(env).await, []);
    assert_eq!(services.find(&team, &db).await.unwrap(), None);
}

/// What the project runs is what the service wrote first.
pub async fn a_link_made_again_changes_nothing(
    (services, env, projects): &(impl MarketplaceStore, impl EnvStore, impl ProjectStore),
) {
    begin(services, projects).await;
    let (team, db) = (team("team_a"), name("shop-db"));
    services.link(&team, &db, link("svc_a", both(), b"url")).await.unwrap().unwrap();
    let wrote = values(env).await;
    let again = services.link(&team, &db, link("svc_a", both(), b"sealed again")).await.unwrap().unwrap();
    assert_eq!(again.changed, BTreeSet::new());
    assert_eq!(values(env).await, wrote);
}

pub async fn a_link_never_takes_the_place_of_a_value_the_team_set(
    (services, env, projects): &(impl MarketplaceStore, impl EnvStore, impl ProjectStore),
) {
    begin(services, projects).await;
    let (team, db) = (team("team_a"), name("shop-db"));
    env.set(&prj("prj_shop"), stored(URL, EnvTarget::Preview, b"their own", 1)).await.unwrap();
    let refused = services.link(&team, &db, link("svc_a", both(), b"url")).await;
    let taken = |by: Option<&str>, target| MarketplaceStoreError::VariableTaken {
        name: weft_domain::EnvName::parse(URL).unwrap(),
        target,
        by: by.map(|id| ServiceId::parse(id).unwrap()),
    };
    assert_eq!(refused, Err(taken(None, EnvTarget::Preview)));
    // Nothing of the link was made, in the environment that was free either.
    let theirs = (EnvTarget::Preview, b"their own".to_vec(), None);
    assert_eq!(values(env).await, std::slice::from_ref(&theirs));
    assert_eq!(services.find(&team, &db).await.unwrap().unwrap().links, BTreeSet::new());

    // The environment that is free takes it, and there another service's link is refused the same way.
    let production = only(EnvTarget::Production);
    services.link(&team, &db, link("svc_a", production.clone(), b"url")).await.unwrap().unwrap();
    let other = services.link(&team, &name("other-db"), link("svc_b", production, b"other")).await;
    assert_eq!(other, Err(taken(Some("svc_a"), EnvTarget::Production)));
    let ours = (EnvTarget::Production, b"url".to_vec(), Some("svc_a".to_owned()));
    assert_eq!(values(env).await, [ours, theirs]);
}

pub async fn a_value_set_by_hand_since_outlives_the_link_and_the_service(
    (services, env, projects): &(impl MarketplaceStore, impl EnvStore, impl ProjectStore),
) {
    begin(services, projects).await;
    let (team, db) = (team("team_a"), name("shop-db"));
    services.link(&team, &db, link("svc_a", both(), b"url")).await.unwrap().unwrap();
    for target in EnvTarget::ALL {
        env.set(&prj("prj_shop"), stored(URL, target, b"managed", 2)).await.unwrap();
    }
    let theirs = |target| (target, b"managed".to_vec(), None);
    let left = services.unlink(&team, &db, &prj("prj_shop"), &only(EnvTarget::Preview)).await.unwrap();
    assert_eq!(left.unwrap().changed, BTreeSet::new(), "nothing the project runs changed");
    assert_eq!(services.delete(&team, &db, Deletes::Any).await.unwrap(), Some(BTreeSet::new()));
    assert_eq!(values(env).await, [theirs(EnvTarget::Production), theirs(EnvTarget::Preview)]);
}

pub async fn links_only_the_teams_own_service_and_project(
    (services, env, projects): &(impl MarketplaceStore, impl EnvStore, impl ProjectStore),
) {
    begin(services, projects).await;
    let (ours, theirs, db) = (team("team_a"), team("team_b"), name("shop-db"));
    services.create(service("team_b", "shop-db", "svc_theirs")).await.unwrap();
    let production = only(EnvTarget::Production);

    // Another team's service, on this team's project; and a project that is gone.
    let crossed = services.link(&theirs, &db, link("svc_theirs", production.clone(), b"url")).await;
    assert_eq!(crossed, Err(MarketplaceStoreError::NoProject));
    let gone = NewLink { project: prj("prj_gone"), ..link("svc_a", production.clone(), b"url") };
    assert_eq!(services.link(&ours, &db, gone).await, Err(MarketplaceStoreError::NoProject));
    assert_eq!(env.list(&prj("prj_gone")).await.unwrap(), []);

    services.link(&ours, &db, link("svc_a", production.clone(), b"url")).await.unwrap().unwrap();
    let crossed = services.unlink(&theirs, &db, &prj("prj_shop"), &production).await.unwrap().unwrap();
    assert_eq!(crossed.changed, BTreeSet::new());
    assert_eq!(services.delete(&theirs, &db, Deletes::Any).await.unwrap(), Some(BTreeSet::new()));
    assert_eq!(services.unlink(&theirs, &db, &prj("prj_shop"), &production).await.unwrap(), None);
    assert_eq!(values(env).await.len(), 1, "what this team linked is as it was");
}

#[macro_export]
macro_rules! marketplace_links_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_links_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_links; async $make, $run;
                a_link_writes_its_variables_and_an_unlink_takes_them_away,
                a_link_made_again_changes_nothing,
                a_link_never_takes_the_place_of_a_value_the_team_set,
                a_value_set_by_hand_since_outlives_the_link_and_the_service,
                links_only_the_teams_own_service_and_project);
        }
    };
    ($make:expr) => {
        mod marketplace_links_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_links; sync $make;
                a_link_writes_its_variables_and_an_unlink_takes_them_away,
                a_link_made_again_changes_nothing,
                a_link_never_takes_the_place_of_a_value_the_team_set,
                a_value_set_by_hand_since_outlives_the_link_and_the_service,
                links_only_the_teams_own_service_and_project);
        }
    };
}
