//! Beginning an install and giving a key up from two sessions at once, and a connection an older release wrote.

use tokio::task::JoinHandle;
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::{InstallBegun, InstallKeyStore, KeySeen, ServerStore, SshInstallStore};

use crate::PgStores;
use crate::connections::Connections;
use crate::tests::{empty, fresh, run};

const NOW: Timestamp = Timestamp::from_millis(1_797_811_200_000);
const KEY: &str = "ssh-ed25519 AAAA weft";

/// What the release before this one writes as a server is connected, naming the columns it knows.
const CONNECT: &str = "INSERT INTO server_connections (id, team, host, ssh_user, port, public_key, sealed_key, created_at) \
                       VALUES ('srv_1', 'team_default', '203.0.113.10', 'root', 22, 'ssh-ed25519 AAAA weft', '\\x01', 7)";

fn srv_1() -> ServerId {
    ServerId::parse("srv_1").unwrap()
}

async fn sql(pool: &Connections, statement: &'static str) {
    sqlx::query(statement).execute(pool).await.unwrap();
}

/// The agent of the install stamped 5 has called with srv_1's own key.
async fn called(stores: &PgStores) {
    let (id, team, signed) = (srv_1(), TeamId::first(), "ed25519:aa");
    stores.admit(&id, &team, 5, signed, None).await.unwrap();
    stores.own_key_used(&id, &team, Some(signed), None).await.unwrap();
}

/// A store whose srv_1 has a key that is due.
async fn due() -> PgStores {
    let (stores, ()) = fresh().await;
    sql(&stores.pool, CONNECT).await;
    sql(&stores.pool, "UPDATE server_connections SET keep_key = false").await;
    called(&stores).await;
    assert_eq!(stores.keys_due(NOW).await.unwrap(), [srv_1()]);
    stores
}

async fn begins(stores: &PgStores, stamp: u64) -> bool {
    let server = srv_1();
    let install = InstallBegun { server: &server, stamp, public_key: KEY, keep_key: false, at: NOW };
    stores.begin_install(install).await.unwrap()
}

/// What a session asks of the store, and whether it succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asks {
    Begin,
    GiveUp,
}

fn asked(stores: &PgStores, asks: Asks) -> JoinHandle<bool> {
    let stores = stores.clone();
    tokio::spawn(async move {
        match asks {
            Asks::Begin => begins(&stores, 9).await,
            Asks::GiveUp => stores.give_up_key(&srv_1(), NOW).await.unwrap().is_some(),
        }
    })
}

/// Until `count` statements wait for a lock another transaction holds.
async fn waiting(stores: &PgStores, count: i64) {
    let held = "SELECT count(*) FROM pg_stat_activity \
                WHERE datname = current_database() AND wait_event_type = 'Lock'";
    while sqlx::query_scalar::<_, i64>(held).fetch_one(&stores.pool).await.unwrap() < count {
        tokio::task::yield_now().await;
    }
}

/// Whether `first` and `second` succeeded, both asked while the connection's row is held, so each has started before
/// either can change it, and `first` goes first.
async fn both_at_once(first: Asks, second: Asks) -> (PgStores, bool, bool) {
    let stores = due().await;
    let mut held = stores.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM server_connections FOR UPDATE").execute(&mut *held).await.unwrap();
    let first = asked(&stores, first);
    waiting(&stores, 1).await;
    let second = asked(&stores, second);
    waiting(&stores, 2).await;
    held.commit().await.unwrap();
    let (first, second) = (first.await.unwrap(), second.await.unwrap());
    (stores, first, second)
}

#[test]
fn an_install_that_begins_as_the_key_is_given_up_never_leaves_both() {
    run(async {
        for (first, second) in [(Asks::Begin, Asks::GiveUp), (Asks::GiveUp, Asks::Begin)] {
            let (stores, won, lost) = both_at_once(first, second).await;
            assert_eq!((won, lost), (true, false), "{first:?}, then {second:?}");
            let key = stores.connection(&TeamId::first(), &srv_1()).await.unwrap().unwrap().key;
            assert_eq!(key.is_some(), first == Asks::Begin);
        }
    });
}

#[test]
fn of_two_that_give_a_key_up_at_once_one_gets_it() {
    run(async {
        let (_, first, second) = both_at_once(Asks::GiveUp, Asks::GiveUp).await;
        assert_eq!((first, second), (true, false));
    });
}

/// The installs that have ended go as a newer one begins, so a server has few rows; one that runs stays.
#[test]
fn a_new_install_clears_the_older_ones_that_ended() {
    run(async {
        let stores = due().await;
        for (stamp, ends) in [(9, true), (10, false), (11, true), (12, true)] {
            assert!(begins(&stores, stamp).await);
            if ends {
                stores.end_install(&srv_1(), stamp, stamp == 9).await.unwrap();
            }
        }
        let left: Vec<i64> = sqlx::query_scalar("SELECT stamp FROM ssh_installs ORDER BY stamp")
            .fetch_all(&stores.pool)
            .await
            .unwrap();
        assert_eq!(left, [10, 12]);
    });
}

/// A server connected before the migration, or by the release before beside this one, keeps its key.
#[test]
fn a_connection_the_release_before_wrote_counts_as_kept() {
    run(async {
        let pool = Connections::to(&empty().await).await;
        crate::migrate::migrate_before(&pool, "ssh_installs").await;
        sql(&pool, CONNECT).await;
        crate::migrate::migrate_first(&pool, crate::migrate::COUNT).await;
        sql(
            &pool,
            "INSERT INTO server_connections (id, team, host, ssh_user, port, created_at) \
             VALUES ('srv_2', 'team_default', '203.0.113.11', 'root', 22, 7)",
        )
        .await;
        let kept: Vec<(bool, i64)> = sqlx::query_as("SELECT keep_key, key_mark FROM server_connections")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(kept, [(true, 0), (true, 0)]);
    });
}

/// A revocation leaves the choice as it was: a key the release before then stores, which sets nothing, stays kept.
#[test]
fn a_key_the_release_before_stores_after_a_revocation_is_kept_if_the_last_was() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(&stores.pool, CONNECT).await;
        assert!(stores.swap_key(&TeamId::first(), &srv_1(), KeySeen::Key(KEY), None).await.unwrap());
        sql(
            &stores.pool,
            "UPDATE server_connections SET public_key = 'ssh-ed25519 BBBB weft', sealed_key = '\\x02' WHERE id = 'srv_1'",
        )
        .await;
        called(&stores).await;
        assert!(stores.keys_due(NOW).await.unwrap().is_empty());
    });
}
