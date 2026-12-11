//! The `InstallKeyStore` contract (decision 0180; `specs/tla/InstallKey.tla`): `weft_testkit::install_key_store_contract!(
//! (store, guard))` for a store that is a `ServerStore` too.

use weft_domain::{AgentReport, Standing, Timestamp};
use weft_ports::{InstallAdmission, InstallKeyStore, ServerStore};

use crate::server_store::{ours, server, team};

use InstallAdmission::{Accepted, Retired, Spent};

async fn admit(store: &impl InstallKeyStore, id: &str, stamp: u64) -> InstallAdmission {
    store.admit(&server(id), &ours(), stamp).await.unwrap()
}

async fn own_key_used(store: &impl InstallKeyStore, id: &str) -> bool {
    store.own_key_used(&server(id), &ours()).await.unwrap()
}

/// An install key is accepted, and again while its answer may have been lost, until the server's own key is used;
/// from then on it and every older one are refused, and a newer install's key is accepted.
pub async fn accepts_an_install_key_until_the_servers_own_key_is_used(store: &impl InstallKeyStore) {
    assert_eq!(admit(store, "srv_1", 5).await, Accepted);
    assert_eq!(admit(store, "srv_1", 5).await, Accepted, "asked again after a lost answer");
    assert!(!own_key_used(store, "srv_1").await);
    assert_eq!(admit(store, "srv_1", 5).await, Spent);
    assert_eq!(admit(store, "srv_1", 3).await, Spent, "an older install's key too");
    assert_eq!(admit(store, "srv_1", 9).await, Accepted, "the server installed again");
    assert!(!own_key_used(store, "srv_1").await);
    assert_eq!(admit(store, "srv_1", 9).await, Spent);
}

/// The own key seals the install keys accepted so far and no further: the old agent's calls, made while the server is
/// installed again and before the new agent presents its key, leave the new install's key working.
pub async fn the_own_key_seals_only_what_was_accepted(store: &impl InstallKeyStore) {
    assert!(!own_key_used(store, "srv_1").await, "a server with no install key accepted yet");
    assert_eq!(admit(store, "srv_1", 5).await, Accepted, "the own key sealed nothing before it");
    assert!(!own_key_used(store, "srv_1").await);
    // Installed again with a key stamped 9; the old agent's call with the own key is served after it.
    assert!(!own_key_used(store, "srv_1").await);
    assert_eq!(admit(store, "srv_1", 9).await, Accepted, "the new install's key still works");
    assert!(!own_key_used(store, "srv_1").await, "the new agent's own key");
    assert_eq!(admit(store, "srv_1", 9).await, Spent);
}

/// Each server's install keys, and each team's, are their own.
pub async fn keeps_each_servers_install_keys_apart(store: &impl InstallKeyStore) {
    assert_eq!(admit(store, "srv_1", 5).await, Accepted);
    assert!(!own_key_used(store, "srv_1").await);
    assert_eq!(admit(store, "srv_2", 5).await, Accepted, "another server");
    assert_eq!(store.admit(&server("srv_1"), &team("team_b"), 5).await.unwrap(), Accepted, "another team");
    assert_eq!(admit(store, "srv_1", 5).await, Spent);
}

/// A removed server's install keys are all refused, whatever their stamps, and the own key's read says it is retired.
pub async fn refuses_every_install_key_of_a_retired_server(store: &(impl ServerStore + InstallKeyStore)) {
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(1)).await.unwrap());
    assert_eq!(admit(store, "srv_1", 5).await, Accepted);
    assert!(store.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(store.retire(&server("srv_1")).await.unwrap());
    assert_eq!(admit(store, "srv_1", 9).await, Retired);
    assert!(own_key_used(store, "srv_1").await);
}

/// A buried server, one never installed, refuses its install keys too; a server with no record is not retired.
pub async fn refuses_every_install_key_of_a_buried_server(store: &(impl ServerStore + InstallKeyStore)) {
    assert!(store.bury(&server("srv_8"), &ours(), Timestamp::from_millis(2)).await.unwrap());
    assert_eq!(admit(store, "srv_8", 5).await, Retired);
    assert!(own_key_used(store, "srv_8").await);
    assert!(!own_key_used(store, "srv_9").await, "a server with no record is not retired");
}

#[macro_export]
macro_rules! install_key_store_contract {
    (async $make:expr, $run:path) => {
        mod install_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(install_keys; async $make, $run;
                accepts_an_install_key_until_the_servers_own_key_is_used, the_own_key_seals_only_what_was_accepted,
                keeps_each_servers_install_keys_apart, refuses_every_install_key_of_a_retired_server,
                refuses_every_install_key_of_a_buried_server);
        }
    };
    ($make:expr) => {
        mod install_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(install_keys; sync $make;
                accepts_an_install_key_until_the_servers_own_key_is_used, the_own_key_seals_only_what_was_accepted,
                keeps_each_servers_install_keys_apart, refuses_every_install_key_of_a_retired_server,
                refuses_every_install_key_of_a_buried_server);
        }
    };
}
