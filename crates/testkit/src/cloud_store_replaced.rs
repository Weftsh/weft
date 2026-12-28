//! The cases of the `CloudStore` contract for an account another takes the place of while a server is made in it
//! (`specs/tla/ServerLifecycle.tla`): its machine would be billed in an account Weft holds no token of.

use weft_domain::{CloudAccount, CloudKind, CloudServer, MonthlyPrice, ScalingMode, ServerId};
use weft_ports::{CloudStore, Disconnected, LimitSet, Reserved};

use super::cloud_store::{allowing, id, ours, reserved, server, theirs};

/// Hetzner's account of the team, with room for `max`, connected with another token than `allowing`'s.
fn another(max: u32) -> CloudAccount {
    CloudAccount { sealed_token: vec![1, 2, 3], ..allowing(CloudKind::Hetzner, max) }
}

/// A server of ours in Hetzner's account.
fn asked(name: &str) -> CloudServer {
    server(name, CloudKind::Hetzner)
}

/// What became of a place for `name` in the account as it was `read`.
async fn reserve(store: &impl CloudStore, read: &CloudAccount, name: &str) -> Reserved {
    store.reserve(read, asked(name), None).await.unwrap()
}

/// The account of ours with Hetzner.
async fn kept(store: &impl CloudStore) -> CloudAccount {
    store.accounts(&ours()).await.unwrap().remove(0)
}

/// `must-fail-stale`.
pub async fn reserves_no_server_in_an_account_replaced_since_it_was_read(store: &impl CloudStore) {
    let read = allowing(CloudKind::Hetzner, 3);
    store.connect(read.clone()).await.unwrap();
    store.connect(another(3)).await.unwrap();
    assert_eq!(reserve(store, &read, "srv_a").await, Reserved::Replaced);
    assert_eq!(store.servers(&ours()).await.unwrap(), [], "a refused one is not kept");
    assert_eq!(reserve(store, &another(3), "srv_a").await, Reserved::Kept);
    assert!(store.forget(&ours(), &id("srv_a")).await.unwrap());

    assert_eq!(store.disconnect(&ours(), CloudKind::Hetzner).await.unwrap(), Disconnected::Done);
    assert_eq!(reserve(store, &another(3), "srv_b").await, Reserved::Replaced, "by none");
    store.connect(read).await.unwrap();
    assert_eq!(reserve(store, &another(3), "srv_b").await, Reserved::Replaced, "disconnected in between");
}

/// What is set of an account without its token, another team's account and one with another provider leave it the
/// account that was read.
pub async fn reserves_a_server_in_an_account_changed_without_its_token(store: &impl CloudStore) {
    let read = allowing(CloudKind::Hetzner, 3);
    store.connect(read.clone()).await.unwrap();
    store.connect(CloudAccount { team: theirs(), ..another(3) }).await.unwrap();
    store.connect(CloudAccount { kind: CloudKind::Vultr, ..another(3) }).await.unwrap();
    let euros = MonthlyPrice::from_decimal("8.49", "EUR");
    assert_eq!(store.set_limit(&read, 2, None).await.unwrap(), LimitSet::Set);
    assert!(store.set_scaling(&ours(), CloudKind::Hetzner, ScalingMode::Off).await.unwrap());
    assert!(store.set_size(&read, Some("cx32".to_owned()), euros).await.unwrap());
    assert_eq!(reserve(store, &read, "srv_a").await, Reserved::Kept);
}

/// Our account with Hetzner as `before`, one with another provider and another team's, and a server kept in each.
async fn a_server_in_each(store: &impl CloudStore, before: &CloudAccount) {
    let their_account = CloudAccount { team: theirs(), ..before.clone() };
    for account in [before.clone(), allowing(CloudKind::Vultr, 3), their_account] {
        store.connect(account).await.unwrap();
    }
    let their_server = CloudServer { team: theirs(), ..asked("srv_t") };
    for server in [asked("srv_a"), server("srv_v", CloudKind::Vultr), their_server] {
        assert!(reserved(store, server).await);
    }
}

/// `must-fail-unchecked`. A server forgotten since, another team's and one with another provider are in nobody's way.
pub async fn connects_no_account_over_a_server_it_was_not_checked_against(store: &impl CloudStore) {
    let before = allowing(CloudKind::Hetzner, 3);
    a_server_in_each(store, &before).await;
    let connect =
        async |max, checked: &[ServerId]| store.connect_checked(another(max), checked).await.unwrap();
    assert_eq!(connect(3, &[]).await, LimitSet::ServerSince, "srv_a was reserved after none were read");
    assert_eq!(connect(3, &[id("srv_gone")]).await, LimitSet::ServerSince);
    assert_eq!(kept(store).await, before, "nothing changed");
    let checked = [id("srv_a"), id("srv_gone")];
    assert_eq!(connect(0, &checked).await, LimitSet::BelowServers(1), "the limit is weighed all the same");
    assert_eq!(connect(3, &checked).await, LimitSet::Set);
    assert_eq!(kept(store).await, another(3));
    assert_eq!(
        store.connect(before.clone()).await.unwrap(),
        LimitSet::Set,
        "checked against none on purpose"
    );
    assert_eq!(kept(store).await, before);
}
