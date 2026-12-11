//! The `InstallKeyStore` contract (decisions 0180, 0181; `specs/tla/InstallKey.tla`, `specs/tla/CallKey.tla`):
//! `weft_testkit::install_key_store_contract!((store, guard))` for a store that is a `ServerStore` too.

use weft_domain::{AgentReport, Standing, Timestamp};
use weft_ports::{InstallAdmission, InstallKeyStore, OwnAdmission, ServerStore};

use crate::server_store::{ours, server, team};

use InstallAdmission::{Accepted, Spent, Taken};
use OwnAdmission::{Admitted, OtherKey, Unsigned};

/// The call key the agent of an install made, a thief's, and the one a later install's agent made.
const AGENT: &str = "ed25519:aa";
const THIEF: &str = "ed25519:bb";
const NEW: &str = "ed25519:cc";

async fn admit(store: &impl InstallKeyStore, id: &str, stamp: u64, key: &str) -> InstallAdmission {
    store.admit(&server(id), &ours(), stamp, key).await.unwrap()
}

async fn own_key(store: &impl InstallKeyStore, id: &str, presented: Option<&str>) -> OwnAdmission {
    store.own_key_used(&server(id), &ours(), presented).await.unwrap()
}

/// srv_1's install stamped `stamp` is first used by the agent holding `key`, which then calls with the server's own key.
async fn installed_and_used(store: &impl InstallKeyStore, stamp: u64, key: &str) {
    assert_eq!(admit(store, "srv_1", stamp, key).await, Accepted);
    assert_eq!(own_key(store, "srv_1", Some(key)).await, Admitted);
}

/// srv_1's install stamped 5, first used by `AGENT`: answered again for it, refused to a copy signed by another key,
/// and an older install's key refused.
async fn install_binds_its_agent(store: &impl InstallKeyStore) {
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Accepted);
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Accepted, "asked again after a lost answer");
    assert_eq!(admit(store, "srv_1", 5, THIEF).await, Taken, "a copy of the install, signed by another");
    assert_eq!(admit(store, "srv_1", 4, THIEF).await, Spent, "an older install's key");
}

/// An install key binds the call key its first call is signed with: answered again with it, however often, even once
/// the server's own key is used, and refused with any other. The server's own key then works only signed with it.
pub async fn binds_the_key_an_install_key_is_first_signed_with(store: &impl InstallKeyStore) {
    install_binds_its_agent(store).await;
    assert_eq!(own_key(store, "srv_1", None).await, Unsigned, "the server's own key alone opens nothing");
    assert_eq!(own_key(store, "srv_1", Some(THIEF)).await, OtherKey);
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Accepted, "only its agent holds the key");
    assert_eq!(admit(store, "srv_1", 5, THIEF).await, Taken);
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
}

/// A newer install's key binds its agent's key, whether or not the old agent's own key was used, and the old agent is
/// refused from then on: its calls, served after the new install's, leave the new one working.
pub async fn a_newer_install_binds_afresh_and_the_old_agent_stops(store: &impl InstallKeyStore) {
    installed_and_used(store, 5, AGENT).await;
    // Installed again: the old agent calls once more before the new one's first call.
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
    assert_eq!(admit(store, "srv_1", 9, NEW).await, Accepted);
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, OtherKey, "the agent installed over");
    assert_eq!(admit(store, "srv_1", 9, NEW).await, Accepted, "the new install's answer was lost");
    assert_eq!(own_key(store, "srv_1", Some(NEW)).await, Admitted);
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Spent, "the old install's key");
    // Installed again keeping its key file: the same key binds for the newer install.
    installed_and_used(store, 13, NEW).await;
}

/// A server installed before call keys has none bound: its own key works unsigned until a call with it is signed, which
/// binds that call's key; a newer install outranks it.
pub async fn a_server_installed_before_call_keys_binds_at_its_first_signed_call(
    store: &impl InstallKeyStore,
) {
    assert_eq!(own_key(store, "srv_1", None).await, Admitted, "unsigned until it signs");
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
    assert_eq!(own_key(store, "srv_1", None).await, Unsigned);
    assert_eq!(own_key(store, "srv_1", Some(THIEF)).await, OtherKey);
    assert_eq!(admit(store, "srv_1", 7, NEW).await, Accepted, "installed again");
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, OtherKey);
    assert_eq!(own_key(store, "srv_1", Some(NEW)).await, Admitted);
}

/// Each server's install keys and call key, and each team's, are their own.
pub async fn keeps_each_servers_keys_apart(store: &impl InstallKeyStore) {
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Accepted);
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
    assert_eq!(admit(store, "srv_2", 5, THIEF).await, Accepted, "another server");
    assert_eq!(own_key(store, "srv_2", Some(THIEF)).await, Admitted);
    assert_eq!(
        store.admit(&server("srv_1"), &team("team_b"), 5, NEW).await.unwrap(),
        Accepted,
        "another team"
    );
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, Admitted);
    assert_eq!(own_key(store, "srv_3", None).await, Admitted, "a server with nothing kept");
}

/// A removed server's install keys are all refused, whatever their stamps and keys, and so is its own key.
pub async fn refuses_every_key_of_a_retired_server(store: &(impl ServerStore + InstallKeyStore)) {
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(1)).await.unwrap());
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Accepted);
    assert!(store.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(store.retire(&server("srv_1")).await.unwrap());
    assert_eq!(admit(store, "srv_1", 9, NEW).await, InstallAdmission::Retired);
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, InstallAdmission::Retired);
    assert_eq!(own_key(store, "srv_1", Some(AGENT)).await, OwnAdmission::Retired);
    assert_eq!(own_key(store, "srv_1", None).await, OwnAdmission::Retired);
}

/// A buried server, one never installed, refuses its keys too, and binds nothing.
pub async fn refuses_every_key_of_a_buried_server(store: &(impl ServerStore + InstallKeyStore)) {
    assert!(store.bury(&server("srv_8"), &ours(), Timestamp::from_millis(2)).await.unwrap());
    assert_eq!(admit(store, "srv_8", 5, AGENT).await, InstallAdmission::Retired);
    assert_eq!(own_key(store, "srv_8", Some(THIEF)).await, OwnAdmission::Retired);
    assert_eq!(own_key(store, "srv_8", None).await, OwnAdmission::Retired);
}

#[macro_export]
macro_rules! install_key_store_contract {
    (async $make:expr, $run:path) => {
        mod install_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(install_keys; async $make, $run;
                binds_the_key_an_install_key_is_first_signed_with, a_newer_install_binds_afresh_and_the_old_agent_stops,
                a_server_installed_before_call_keys_binds_at_its_first_signed_call, keeps_each_servers_keys_apart,
                refuses_every_key_of_a_retired_server, refuses_every_key_of_a_buried_server);
        }
    };
    ($make:expr) => {
        mod install_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(install_keys; sync $make;
                binds_the_key_an_install_key_is_first_signed_with, a_newer_install_binds_afresh_and_the_old_agent_stops,
                a_server_installed_before_call_keys_binds_at_its_first_signed_call, keeps_each_servers_keys_apart,
                refuses_every_key_of_a_retired_server, refuses_every_key_of_a_buried_server);
        }
    };
}
