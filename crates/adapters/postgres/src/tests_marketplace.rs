//! A marketplace service on Postgres beside what another control plane does: its links while their project is deleted, and
//! the team's last service, each interleaving forced from a second connection.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::marketplace::{MarketplaceName, MarketplaceService};
use weft_domain::{AgentReport, EnvTarget, ProjectId, ServiceId, TeamId, Timestamp};
use weft_ports::{EnvStore, MarketplaceStore, MarketplaceStoreError, NewLink, ServerStore, StoredEnv};
use weft_testkit::env_store::stored;

use crate::tests::failover::waiting_on_a_lock;
use crate::tests::{empty, fresh, run};
use crate::{Connections, PgStores};

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn db() -> MarketplaceName {
    MarketplaceName::parse("shop-db").unwrap()
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

fn link() -> NewLink {
    let service = Some(ServiceId::parse("svc_a").unwrap());
    let url = StoredEnv { service, ..stored("DATABASE_URL", EnvTarget::Production, b"url", 1) };
    NewLink { project: shop(), targets: BTreeSet::from([EnvTarget::Production]), variables: vec![url] }
}

async fn with_a_service_and_a_project() -> PgStores {
    let (stores, ()) = fresh().await;
    let service = weft_testkit::marketplace_store::service("team_a", "shop-db", "svc_a");
    MarketplaceStore::create(&stores, service).await.unwrap();
    let project = weft_testkit::project_store::project("prj_shop", "team_a", "shop");
    weft_ports::ProjectStore::create(&stores, project).await.unwrap();
    stores
}

/// Deletes `prj_shop` as `delete_project` does, and stops before the end for `meanwhile` to run into it.
async fn deleting_the_project<F: Future<Output = ()>>(stores: &PgStores, meanwhile: F) {
    let mut tx = stores.pool.begin().await.unwrap();
    for step in [
        "SELECT id FROM projects WHERE id = $1 FOR UPDATE",
        "DELETE FROM marketplace_links WHERE project = $1",
    ] {
        sqlx::query(step).bind("prj_shop").execute(&mut *tx).await.unwrap();
    }
    meanwhile.await;
    sqlx::query("DELETE FROM projects WHERE id = $1").bind("prj_shop").execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[test]
fn a_link_made_while_the_project_is_deleted_leaves_nothing_behind() {
    run(async {
        let stores = with_a_service_and_a_project().await;
        let mut linking = None;
        deleting_the_project(&stores, async {
            let of = stores.clone();
            linking = Some(tokio::spawn(async move { of.link(&team(), &db(), link()).await }));
            while !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await;
        assert_eq!(linking.unwrap().await.unwrap(), Err(MarketplaceStoreError::NoProject));
        assert_eq!(EnvStore::list(&stores, &shop()).await.unwrap(), []);
        assert_eq!(stores.find(&team(), &db()).await.unwrap().unwrap().links, BTreeSet::new());
    });
}

/// A change to where a service stands used to write every link it had read again, a deleted project's among them.
#[test]
fn a_status_change_while_the_project_is_deleted_brings_no_link_back() {
    run(async {
        let stores = with_a_service_and_a_project().await;
        stores.link(&team(), &db(), link()).await.unwrap().unwrap();
        let running = weft_testkit::marketplace_store::started();
        let mut changing = None;
        deleting_the_project(&stores, async {
            let of = stores.clone();
            let change = tokio::spawn(async move { of.change(&team(), &db(), running).await });
            // Over at once now, as it touches no link; it used to wait here for the deletion, its links already read.
            while !change.is_finished() && !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            changing = Some(change);
        })
        .await;
        changing.unwrap().await.unwrap().unwrap().unwrap();
        assert_eq!(stores.find(&team(), &db()).await.unwrap().unwrap().links, BTreeSet::new());
    });
}

/// Another control plane holds the team's lock and makes its last service. The key was hashed by the program, with a hasher
/// Rust may change between releases: two of them side by side in an upgrade held two locks, and both made the last one.
#[test]
fn a_service_made_beside_another_control_planes_waits_and_is_counted_after_it() {
    use weft_domain::marketplace::MAX_SERVICES;
    run(async {
        let (stores, ()) = fresh().await;
        let service = |n: usize| {
            weft_testkit::marketplace_store::service("team_a", &format!("s{n}"), &format!("svc_{n}"))
        };
        for n in 2..=MAX_SERVICES {
            MarketplaceStore::create(&stores, service(n)).await.unwrap();
        }
        let mut tx = stores.pool.begin().await.unwrap();
        let held = "SELECT pg_advisory_xact_lock(hashtextextended('marketplace:' || $1, 0))";
        sqlx::query(held).bind("team_a").execute(&mut *tx).await.unwrap();
        let of = stores.clone();
        let making = tokio::spawn(async move { MarketplaceStore::create(&of, service(0)).await });
        while !making.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let last = "INSERT INTO marketplace_services (id, team, name, template, status, sealed_password, created_at) \
                    SELECT 'svc_1', team, 's1', template, status, sealed_password, created_at \
                    FROM marketplace_services WHERE id = 'svc_2'";
        sqlx::query(last).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(making.await.unwrap(), Err(MarketplaceStoreError::TooMany));
        assert_eq!(stores.of_team(&team()).await.unwrap().len(), MAX_SERVICES);
    });
}

/// Two control planes that both read that `shop-db` is due, each over connections of its own, and a person who asks for a
/// backup in the same moment: one of the three begins, and the minute is taken (`specs/tla/ServiceOps.tla`).
#[test]
fn of_two_looks_and_a_person_at_the_same_time_one_begins_a_backup() {
    use weft_domain::marketplace::{MarketplaceBackupConfig, NewWork};
    use weft_domain::{BackupId, BucketPlace, CronSchedule, ServiceWorkId, Timestamp};
    use weft_ports::ScheduledBackups;

    run(async {
        let stores = with_a_service_and_a_project().await;
        let service = stores.change(&team(), &db(), weft_testkit::marketplace_store::started()).await;
        let service = service.unwrap().unwrap();
        let config = MarketplaceBackupConfig {
            service: service.id.clone(),
            team: team(),
            place: BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap(),
            access_key: "AKIAEXAMPLE".into(),
            sealed_secret: vec![1],
            schedule: Some(CronSchedule::parse("* * * * *").unwrap()),
            connected_at: Timestamp::from_millis(1),
        };
        stores.set_backup_config(config.clone()).await.unwrap();
        for round in 1..=10_u64 {
            let now = Timestamp::from_millis(round * 60_000);
            assert_eq!(stores.due(now).await.unwrap(), [(team(), db())]);
            let ids = |who: &str| {
                let id = format!("{who}_{round}");
                let work = ServiceWorkId::parse(&format!("wrk_{id}")).unwrap();
                (work, BackupId::parse(&format!("bak_{id}")).unwrap())
            };
            let (work, backup) = ids("asked");
            let asked = NewWork::Backup(Box::new(service.new_backup(backup, config.place.clone(), now)));
            let (ours, name) = (team(), db());
            let (one, other, person) = tokio::join!(
                stores.take_turn(&ours, &name, ids("one"), now),
                stores.take_turn(&ours, &name, ids("other"), now),
                stores.begin(&ours, &name, work, asked, now),
            );
            let begun = [one.unwrap().is_some(), other.unwrap().is_some(), person.is_ok()];
            assert_eq!(begun.iter().filter(|begun| **begun).count(), 1, "{begun:?}");
            assert_eq!(stores.due(now).await.unwrap(), [], "the minute is taken, whoever began");
            assert_eq!(stores.backups(&team(), &service.id).await.unwrap().len(), round as usize);
            let work = stores.find(&team(), &db()).await.unwrap().unwrap().work.unwrap().id;
            let ended = weft_domain::marketplace::WorkEnd::Failed("made up".into());
            stores.finish(&team(), &db(), &work, ended, now).await.unwrap().unwrap();
        }
    });
}

/// A server, an app and a service from before a service held memory: the service holds none and names no image, the server runs
/// no services until its agent says so, and the app's room is counted as it was.
#[test]
fn an_upgrade_leaves_a_service_from_before_holding_nothing() {
    run(async {
        let url = empty().await;
        let pool = Connections::to(&url).await;
        crate::migrate::migrate_before(&pool, "service_memory").await;
        for rows in [
            "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, memory_mb) \
             VALUES ('srv_1', 'team_a', '0.1.0', 1, 1, 1024)",
            "INSERT INTO placements (project, environment, server, memory_mb, placed_at) \
             VALUES ('prj_shop', 'production', 'srv_1', 512, 2)",
            "INSERT INTO marketplace_services (id, team, name, template, status, server, port, sealed_password, \
             created_at) VALUES ('svc_a', 'team_a', 'shop-db', 'neon', 'running', 'srv_1', 5432, 'pw', 3)",
        ] {
            sqlx::query(rows).execute(&pool).await.unwrap();
        }
        let stores = PgStores::connect(&url).await.unwrap();
        let kept = stores.find(&team(), &db()).await.unwrap().unwrap();
        assert_eq!((kept.server.is_some(), kept.image, kept.memory_mb), (true, None, None));

        let cache = |memory_mb| MarketplaceService {
            server: kept.server.clone(),
            memory_mb: Some(memory_mb),
            ..weft_testkit::marketplace_store::service("team_a", "cache", "svc_b")
        };
        assert_eq!(stores.create(cache(1)).await, Err(MarketplaceStoreError::RunsNoServices));
        let report = AgentReport { runs_services: true, ..AgentReport::new("0.2.0", Some(1024)) };
        let srv_1 = kept.server.clone().unwrap();
        assert!(stores.seen(&srv_1, &team(), &report, Timestamp::from_millis(4)).await.unwrap());
        assert_eq!(stores.create(cache(513)).await, Err(MarketplaceStoreError::NoRoom), "the app has 512");
        stores.create(cache(512)).await.unwrap();
    });
}
