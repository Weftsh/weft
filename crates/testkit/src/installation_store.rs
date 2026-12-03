//! The `InstallationStore` contract: `weft_testkit::installation_store_contract!((store, guard))`. An installation
//! belongs to one team: a second team never takes it, and it is free again only once unlinked (decision 0045).

use weft_domain::{AccountKind, Installation, TeamId};
use weft_ports::{InstallationStore, Linked};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

pub fn installation(id: u64, account: &str, of: &str) -> Installation {
    Installation { id, account: account.to_owned(), kind: AccountKind::Organization, team: team(of) }
}

pub async fn links_an_installation_once_and_says_so(store: &impl InstallationStore) {
    assert_eq!(store.link(&installation(7, "acme", "team_a")).await.unwrap(), Linked::Now);
    assert_eq!(store.link(&installation(7, "acme", "team_a")).await.unwrap(), Linked::Already);
    assert_eq!(store.get(7).await.unwrap(), Some(installation(7, "acme", "team_a")));
    assert_eq!(store.get(8).await.unwrap(), None);
}

pub async fn never_moves_an_installation_to_another_team(store: &impl InstallationStore) {
    store.link(&installation(7, "acme", "team_a")).await.unwrap();
    assert_eq!(
        store.link(&installation(7, "acme", "team_b")).await.unwrap(),
        Linked::ToAnotherTeam(team("team_a"))
    );
    assert_eq!(store.get(7).await.unwrap().map(|i| i.team), Some(team("team_a")));
    assert!(store.of_team(&team("team_b")).await.unwrap().is_empty());
}

pub async fn lists_a_teams_own_installations(store: &impl InstallationStore) {
    store.link(&installation(9, "octocat", "team_a")).await.unwrap();
    store.link(&installation(7, "acme", "team_a")).await.unwrap();
    store.link(&installation(8, "globex", "team_b")).await.unwrap();
    let ids: Vec<u64> = store.of_team(&team("team_a")).await.unwrap().iter().map(|i| i.id).collect();
    assert_eq!(ids, [7, 9]);
}

pub async fn an_unlinked_installation_is_free_for_any_team(store: &impl InstallationStore) {
    store.link(&installation(7, "acme", "team_a")).await.unwrap();
    assert!(store.unlink(7).await.unwrap());
    assert!(!store.unlink(7).await.unwrap());
    assert!(store.of_team(&team("team_a")).await.unwrap().is_empty());
    assert_eq!(store.link(&installation(7, "acme", "team_b")).await.unwrap(), Linked::Now);
}

#[macro_export]
macro_rules! installation_store_contract {
    (async $make:expr, $run:path) => {
        mod installation_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(installation_store; async $make, $run;
                links_an_installation_once_and_says_so, never_moves_an_installation_to_another_team,
                lists_a_teams_own_installations, an_unlinked_installation_is_free_for_any_team);
        }
    };
    ($make:expr) => {
        mod installation_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(installation_store; sync $make;
                links_an_installation_once_and_says_so, never_moves_an_installation_to_another_team,
                lists_a_teams_own_installations, an_unlinked_installation_is_free_for_any_team);
        }
    };
}
