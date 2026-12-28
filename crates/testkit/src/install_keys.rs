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
    store.admit(&server(id), &ours(), stamp, key, None).await.unwrap()
}

async fn own_key(store: &impl InstallKeyStore, id: &str, presented: Option<&str>) -> OwnAdmission {
    store.own_key_used(&server(id), &ours(), presented, None).await.unwrap()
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
        store.admit(&server("srv_1"), &team("team_b"), 5, NEW, None).await.unwrap(),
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

/// When the store says srv_1's agent last called.
async fn last_seen(store: &impl ServerStore) -> u64 {
    store.list(&ours()).await.unwrap().first().expect("srv_1 called").last_seen.as_millis()
}

/// A call either key is admitted on, and which shows its server is there, is the last one it made, never an earlier one.
pub async fn takes_an_admitted_call_for_a_sign_of_its_server(store: &(impl ServerStore + InstallKeyStore)) {
    let (id, at) = (server("srv_1"), |millis| Some(Timestamp::from_millis(millis)));
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&id, &ours(), &report, Timestamp::from_millis(10)).await.unwrap());
    assert_eq!(store.admit(&id, &ours(), 5, AGENT, at(20)).await.unwrap(), Accepted);
    assert_eq!(last_seen(store).await, 20, "an install's key");
    assert_eq!(store.own_key_used(&id, &ours(), Some(AGENT), at(30)).await.unwrap(), Admitted);
    assert_eq!(last_seen(store).await, 30, "its own");
    assert_eq!(store.own_key_used(&id, &ours(), Some(AGENT), None).await.unwrap(), Admitted);
    assert_eq!(store.own_key_used(&id, &ours(), Some(AGENT), at(25)).await.unwrap(), Admitted);
    assert_eq!(store.admit(&id, &ours(), 5, AGENT, at(25)).await.unwrap(), Accepted);
    assert_eq!(last_seen(store).await, 30, "never an earlier one");
}

/// Nor is a call that is refused a sign of its server, nor another team's that says its name.
pub async fn takes_no_other_call_for_a_sign_of_a_server(store: &(impl ServerStore + InstallKeyStore)) {
    let (id, at) = (server("srv_1"), Some(Timestamp::from_millis(40)));
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&id, &ours(), &report, Timestamp::from_millis(30)).await.unwrap());
    assert_eq!(admit(store, "srv_1", 5, AGENT).await, Accepted);
    assert_eq!(store.own_key_used(&id, &ours(), Some(THIEF), at).await.unwrap(), OtherKey);
    assert_eq!(store.own_key_used(&id, &ours(), None, at).await.unwrap(), Unsigned);
    assert_eq!(store.admit(&id, &ours(), 5, THIEF, at).await.unwrap(), Taken);
    assert_eq!(store.admit(&id, &ours(), 4, AGENT, at).await.unwrap(), Spent);
    assert_eq!(store.admit(&id, &team("team_b"), 5, NEW, at).await.unwrap(), Accepted, "not its team");
    assert_eq!(store.own_key_used(&id, &team("team_b"), Some(NEW), at).await.unwrap(), Admitted);
    assert_eq!(last_seen(store).await, 30, "none that is not its own agent's");
}

/// A server's first call is the one that says what the server is: no other makes a record of it.
pub async fn makes_no_server_of_a_sign_of_one(store: &(impl ServerStore + InstallKeyStore)) {
    let at = Some(Timestamp::from_millis(10));
    assert_eq!(store.admit(&server("srv_1"), &ours(), 5, AGENT, at).await.unwrap(), Accepted);
    assert_eq!(store.own_key_used(&server("srv_1"), &ours(), Some(AGENT), at).await.unwrap(), Admitted);
    assert!(store.list(&ours()).await.unwrap().is_empty());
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
                refuses_every_key_of_a_retired_server, refuses_every_key_of_a_buried_server,
                takes_an_admitted_call_for_a_sign_of_its_server, takes_no_other_call_for_a_sign_of_a_server,
                makes_no_server_of_a_sign_of_one);
        }
    };
    ($make:expr) => {
        mod install_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(install_keys; sync $make;
                binds_the_key_an_install_key_is_first_signed_with, a_newer_install_binds_afresh_and_the_old_agent_stops,
                a_server_installed_before_call_keys_binds_at_its_first_signed_call, keeps_each_servers_keys_apart,
                refuses_every_key_of_a_retired_server, refuses_every_key_of_a_buried_server,
                takes_an_admitted_call_for_a_sign_of_its_server, takes_no_other_call_for_a_sign_of_a_server,
                makes_no_server_of_a_sign_of_one);
        }
    };
}
