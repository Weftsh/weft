//! The `SshInstallStore` contract (decision 0251; `specs/tla/SshKeyGivenUp.tla`):
//! `weft_testkit::ssh_install_store_contract!((store, guard))` for a store that is a `ServerStore` and an
//! `InstallKeyStore` too.

use std::time::Duration;

use weft_domain::connect::INSTALL_RUNS_AT_MOST;
use weft_domain::{ConnectionKey, ServerConnection, ServerId, SshTarget, TeamId, Timestamp};
use weft_ports::{
    InstallAdmission, InstallBegun, InstallKeyStore, KeySeen, OwnAdmission, ServerStore, SshInstallStore,
};

use crate::server_store::{ours, server, team};

/// All a case needs of a store.
pub trait Stores: ServerStore + InstallKeyStore + SshInstallStore {}
impl<S: ServerStore + InstallKeyStore + SshInstallStore> Stores for S {}

/// The key each server is connected with, and one that takes its place.
const FIRST: &str = "ssh-ed25519 AAAA weft";
const NEXT: &str = "ssh-ed25519 BBBB weft";

/// When every install here begins.
const BEGAN: Timestamp = Timestamp::from_millis(1_797_811_200_000);

fn key(public_key: &str) -> ConnectionKey {
    ConnectionKey { public_key: public_key.to_owned(), sealed_key: public_key.bytes().rev().collect() }
}

/// `team`'s server `id`, connected with `FIRST`.
async fn connected(store: &impl Stores, id: &str, team: TeamId, keep_key: bool) -> ServerId {
    let connection = ServerConnection {
        id: server(id),
        team,
        target: SshTarget::parse("203.0.113.10", None, None).unwrap(),
        key: Some(key(FIRST)),
        host_key: None,
        keep_key,
        key_mark: 0,
        created_at: Timestamp::from_millis(7),
    };
    store.connect(connection, None).await.unwrap().unwrap();
    server(id)
}

/// srv_1, whose key nobody said to keep.
async fn srv_1(store: &impl Stores) -> ServerId {
    connected(store, "srv_1", ours(), false).await
}

/// srv_1, whose first key was revoked and which holds `NEXT`, stored by a rotation stamped `stamp`.
async fn made_anew(store: &impl Stores, stamp: u64) -> ServerId {
    let id = srv_1(store).await;
    assert!(store.swap_key(&ours(), &id, KeySeen::Key(FIRST), None).await.unwrap());
    let none = KeySeen::NoKey { stamp };
    assert!(store.swap_key(&ours(), &id, none, Some(key(NEXT))).await.unwrap());
    id
}

/// Whether the install over SSH of `id` stamped `stamp` began, having read `public_key`.
async fn begins(store: &impl Stores, id: &ServerId, stamp: u64, public_key: &str, keep_key: bool) -> bool {
    store.begin_install(InstallBegun { server: id, stamp, public_key, keep_key, at: BEGAN }).await.unwrap()
}

/// The install over SSH stamped `stamp` began with the key held, and ended as `worked` says.
async fn installed(store: &impl Stores, id: &ServerId, stamp: u64, worked: bool) {
    let held = store.connection(&ours(), id).await.unwrap().unwrap().key.unwrap();
    assert!(begins(store, id, stamp, &held.public_key, false).await);
    store.end_install(id, stamp, worked).await.unwrap();
}

/// The agent of the install stamped `stamp` is handed srv_1's own key, and calls with it.
async fn agent_calls(store: &impl Stores, stamp: u64) {
    let (id, signed) = (server("srv_1"), format!("ed25519:{stamp:02x}"));
    assert_eq!(store.admit(&id, &ours(), stamp, &signed, None).await.unwrap(), InstallAdmission::Accepted);
    let own = store.own_key_used(&id, &ours(), Some(&signed), None).await.unwrap();
    assert_eq!(own, OwnAdmission::Admitted);
}

/// At `now` no key is due, and srv_1's is not given up.
async fn stays_at(store: &impl Stores, now: Timestamp, why: &str) {
    let id = server("srv_1");
    assert!(store.keys_due(now).await.unwrap().is_empty(), "{why}");
    let before = store.connection(&ours(), &id).await.unwrap();
    assert_eq!(store.give_up_key(&id, now).await.unwrap(), None, "{why}");
    assert_eq!(store.connection(&ours(), &id).await.unwrap(), before, "{why}");
}

async fn stays(store: &impl Stores, why: &str) {
    stays_at(store, BEGAN, why).await;
}

/// At `now` srv_1's key is due, and is given up once, with the connection as it was.
async fn goes_at(store: &impl Stores, now: Timestamp) {
    let id = server("srv_1");
    assert_eq!(store.keys_due(now).await.unwrap(), std::slice::from_ref(&id));
    let before = store.connection(&ours(), &id).await.unwrap().unwrap();
    assert!(before.key.is_some());
    assert_eq!(store.give_up_key(&id, now).await.unwrap().as_ref(), Some(&before));
    let after = store.connection(&ours(), &id).await.unwrap().unwrap();
    assert_eq!(after, ServerConnection { key: None, ..before });
    stays_at(store, now, "given up").await;
}

async fn goes(store: &impl Stores) {
    goes_at(store, BEGAN).await;
}

pub async fn due_after_an_install_by_the_script_once_its_agent_has_called(store: &impl Stores) {
    let id = srv_1(store).await;
    stays(store, "nothing was installed").await;
    assert_eq!(store.admit(&id, &ours(), 5, "ed25519:05", None).await.unwrap(), InstallAdmission::Accepted);
    stays(store, "its agent has not called with the server's own key").await;
    agent_calls(store, 5).await;
    goes(store).await;
}

pub async fn due_after_an_install_over_ssh_that_worked_and_a_call_of_it(store: &impl Stores) {
    let id = srv_1(store).await;
    installed(store, &id, 5, true).await;
    stays(store, "its agent has not called").await;
    agent_calls(store, 3).await;
    stays(store, "only an older install's agent has called").await;
    agent_calls(store, 5).await;
    goes(store).await;
}

pub async fn not_due_while_an_install_over_ssh_runs(store: &impl Stores) {
    let id = srv_1(store).await;
    assert!(begins(store, &id, 5, FIRST, false).await);
    installed(store, &id, 7, true).await;
    agent_calls(store, 7).await;
    stays(store, "the first runs, though a second has ended").await;
    store.end_install(&id, 5, false).await.unwrap();
    goes(store).await;
}

pub async fn not_due_after_an_install_that_failed_until_a_newer_one_worked(store: &impl Stores) {
    let id = srv_1(store).await;
    installed(store, &id, 5, false).await;
    agent_calls(store, 5).await;
    stays(store, "it failed, though its agent called").await;
    store.end_install(&id, 5, true).await.unwrap();
    stays(store, "an install ends once").await;
    installed(store, &id, 7, true).await;
    stays(store, "the newer one's agent has not called").await;
    agent_calls(store, 7).await;
    goes(store).await;
}

/// An install cut off runs for its 12 minutes, then counts as failed.
pub async fn an_install_that_never_ended_counts_as_failed_after_its_time(store: &impl Stores) {
    let id = srv_1(store).await;
    let over = BEGAN.plus(INSTALL_RUNS_AT_MOST);
    assert!(begins(store, &id, 5, FIRST, false).await);
    agent_calls(store, 5).await;
    stays_at(store, over, "it counts as failed").await;
    agent_calls(store, 7).await;
    stays_at(store, over.minus(Duration::from_millis(1)), "it runs yet").await;
    goes_at(store, over).await;
}

/// One that says after its 12 minutes that it worked counts as one that did.
pub async fn an_install_that_ends_after_its_time_counts_as_it_ended(store: &impl Stores) {
    let id = srv_1(store).await;
    let over = BEGAN.plus(INSTALL_RUNS_AT_MOST);
    assert!(begins(store, &id, 5, FIRST, false).await);
    agent_calls(store, 5).await;
    stays_at(store, over, "it counts as failed").await;
    store.end_install(&id, 5, true).await.unwrap();
    goes_at(store, over).await;
}

/// The choice holds from the install that says so, through one that does not say and a rotation, until the revocation.
pub async fn not_due_when_kept(store: &impl Stores) {
    let id = connected(store, "srv_1", ours(), true).await;
    installed(store, &id, 5, true).await;
    agent_calls(store, 5).await;
    stays(store, "kept since the connect, and the install did not ask").await;
    assert!(store.swap_key(&ours(), &id, KeySeen::Key(FIRST), None).await.unwrap());
    let none = KeySeen::NoKey { stamp: 8 };
    assert!(store.swap_key(&ours(), &id, none, Some(key(NEXT))).await.unwrap());
    assert!(begins(store, &id, 9, NEXT, true).await);
    store.end_install(&id, 9, true).await.unwrap();
    agent_calls(store, 9).await;
    stays(store, "the install asked").await;
    assert!(store.swap_key(&ours(), &id, KeySeen::Key(NEXT), Some(key(FIRST))).await.unwrap());
    stays(store, "the key that took its place is kept too").await;
}

pub async fn not_due_for_a_key_made_anew_until_a_later_installs_agent_calls(store: &impl Stores) {
    let id = srv_1(store).await;
    installed(store, &id, 5, true).await;
    agent_calls(store, 5).await;
    assert!(store.swap_key(&ours(), &id, KeySeen::Key(FIRST), None).await.unwrap());
    let none = KeySeen::NoKey { stamp: 8 };
    assert!(store.swap_key(&ours(), &id, none, Some(key(NEXT))).await.unwrap());
    stays(store, "the call was before the key").await;
    agent_calls(store, 9).await;
    goes(store).await;
}

/// The install was made before the key was stored, and its agent first calls after: by the script.
pub async fn not_due_by_a_script_made_before_the_key(store: &impl Stores) {
    made_anew(store, 8).await;
    agent_calls(store, 6).await;
    stays(store, "the script was made before the key").await;
    agent_calls(store, 9).await;
    goes(store).await;
}

/// The same over SSH: stamped before the key was stored, it read the key after.
pub async fn not_due_by_an_install_over_ssh_stamped_before_the_key(store: &impl Stores) {
    let id = made_anew(store, 8).await;
    installed(store, &id, 6, true).await;
    agent_calls(store, 6).await;
    stays(store, "the install was stamped before the key").await;
    installed(store, &id, 9, true).await;
    agent_calls(store, 9).await;
    goes(store).await;
}

/// An install whose key was swapped, revoked or never held does not begin, and leaves nothing: no choice, no row.
pub async fn begins_only_while_the_key_it_read_is_held(store: &impl Stores) {
    let id = srv_1(store).await;
    assert!(!begins(store, &id, 5, NEXT, true).await, "another key is held");
    assert!(!begins(store, &server("srv_never"), 5, FIRST, true).await);
    store.end_install(&id, 4, true).await.unwrap();
    store.end_install(&server("srv_never"), 5, true).await.unwrap();
    agent_calls(store, 3).await;
    goes(store).await;
    assert!(!begins(store, &id, 6, FIRST, true).await, "none is held");
}

/// Two installs of one server never have one stamp; if they did, the second is an error and changes nothing.
pub async fn refuses_a_second_install_of_one_stamp(store: &impl Stores) {
    let id = srv_1(store).await;
    installed(store, &id, 5, true).await;
    let again = InstallBegun { server: &id, stamp: 5, public_key: FIRST, keep_key: true, at: BEGAN };
    assert!(store.begin_install(again).await.is_err());
    agent_calls(store, 5).await;
    goes(store).await;
}

/// An older install that begins after a newer one ended leaves the newer one there: it is still the one that counts.
pub async fn an_older_install_never_clears_the_newest(store: &impl Stores) {
    let id = srv_1(store).await;
    installed(store, &id, 7, false).await;
    installed(store, &id, 5, true).await;
    agent_calls(store, 7).await;
    stays(store, "the newest failed").await;
}

/// Every team's, by id, and only those that are due.
pub async fn lists_every_teams_servers_that_are_due(store: &impl Stores) {
    connected(store, "srv_2", ours(), false).await;
    for (id, whose) in [("srv_3", team("team_b")), ("srv_1", ours())] {
        connected(store, id, whose.clone(), false).await;
        let signed = Some("ed25519:aa");
        assert_eq!(
            store.admit(&server(id), &whose, 5, "ed25519:aa", None).await.unwrap(),
            InstallAdmission::Accepted
        );
        assert_eq!(
            store.own_key_used(&server(id), &whose, signed, None).await.unwrap(),
            OwnAdmission::Admitted
        );
    }
    assert_eq!(store.keys_due(BEGAN).await.unwrap(), [server("srv_1"), server("srv_3")]);
    let given_up = store.give_up_key(&server("srv_3"), BEGAN).await.unwrap().unwrap();
    assert_eq!((given_up.team, given_up.key), (team("team_b"), Some(key(FIRST))));
    assert_eq!(store.keys_due(BEGAN).await.unwrap(), [server("srv_1")], "the other's stays");
}

/// Removing a server forgets its connection, and its installs with it: none counts for one connected after.
pub async fn forgets_a_removed_servers_installs(store: &impl Stores) {
    let id = srv_1(store).await;
    assert!(begins(store, &id, 5, FIRST, false).await);
    assert!(!store.disconnect(&team("team_b"), &id).await.unwrap());
    agent_calls(store, 7).await;
    stays(store, "not another team's to forget").await;
    assert!(store.disconnect(&ours(), &id).await.unwrap());
    assert_eq!(store.give_up_key(&id, BEGAN).await.unwrap(), None);
    srv_1(store).await;
    goes(store).await;
}

#[macro_export]
macro_rules! ssh_install_store_contract {
    (async $make:expr, $run:path) => {
        $crate::ssh_install_store_contract!(@cases async $make, $run);
    };
    ($make:expr) => {
        $crate::ssh_install_store_contract!(@cases sync $make);
    };
    (@cases $($how:tt)*) => {
        mod ssh_install_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(ssh_installs; $($how)*;
                due_after_an_install_by_the_script_once_its_agent_has_called,
                due_after_an_install_over_ssh_that_worked_and_a_call_of_it, not_due_while_an_install_over_ssh_runs,
                not_due_after_an_install_that_failed_until_a_newer_one_worked,
                an_install_that_never_ended_counts_as_failed_after_its_time,
                an_install_that_ends_after_its_time_counts_as_it_ended, not_due_when_kept,
                not_due_for_a_key_made_anew_until_a_later_installs_agent_calls,
                not_due_by_a_script_made_before_the_key, not_due_by_an_install_over_ssh_stamped_before_the_key,
                begins_only_while_the_key_it_read_is_held, refuses_a_second_install_of_one_stamp,
                an_older_install_never_clears_the_newest, lists_every_teams_servers_that_are_due,
                forgets_a_removed_servers_installs);
        }
    };
}
