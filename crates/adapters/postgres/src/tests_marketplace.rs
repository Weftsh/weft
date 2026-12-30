//! A marketplace service on Postgres beside what another control plane does: its links while their project is deleted, and
//! the team's last service, each interleaving forced from a second connection.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::marketplace::{MarketplaceName, MarketplaceService, PortTaken};
use weft_domain::{AgentReport, EnvTarget, ProjectId, ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::{
    Deletes, EnvStore, MarketplaceStore, MarketplaceStoreError, NewLink, ServerStore, StoredEnv,
};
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

/// Another control plane has linked `other-db` and not ended yet: this link waits for it, and then finds its port taken. It
/// held the project only against its deletion, and wrote beside the other (`specs/tla/ServiceLinksMC.must-fail-shares.cfg`).
#[test]
fn a_link_made_beside_another_on_its_port_waits_and_is_refused_after_it() {
    run(async {
        let stores = with_a_service_and_a_project().await;
        let other = weft_testkit::marketplace_store::service("team_a", "other-db", "svc_b");
        MarketplaceStore::create(&stores, other).await.unwrap();
        let mut tx = stores.pool.begin().await.unwrap();
        for step in [
            "SELECT id FROM marketplace_services WHERE id = 'svc_b' FOR UPDATE",
            "SELECT id FROM projects WHERE id = 'prj_shop' FOR NO KEY UPDATE",
            "INSERT INTO marketplace_links (service, project, target) VALUES ('svc_b', 'prj_shop', 'production')",
        ] {
            sqlx::query(step).execute(&mut *tx).await.unwrap();
        }
        let of = stores.clone();
        let linking = tokio::spawn(async move { of.link(&team(), &db(), link()).await });
        while !linking.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        tx.commit().await.unwrap();
        let by = MarketplaceName::parse("other-db").unwrap();
        let taken = PortTaken { port: 5432, target: EnvTarget::Production, by };
        assert_eq!(linking.await.unwrap(), Err(MarketplaceStoreError::PortTaken(taken)));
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
        let mut changing = None;
        deleting_the_project(&stores, async {
            let of = stores.clone();
            let change =
                tokio::spawn(async move { weft_testkit::marketplace_store::starts(&of, "svc_a").await });
            // Over at once now, as it touches no link; it used to wait here for the deletion, its links already read.
            while !change.is_finished() && !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            changing = Some(change);
        })
        .await;
        changing.unwrap().await.unwrap();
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
    use weft_domain::marketplace::{BackupKey, MarketplaceBackupConfig, NewWork};
    use weft_domain::{BackupId, BucketPlace, CronSchedule, ServiceWorkId, Timestamp};
    use weft_ports::ScheduledBackups;

    run(async {
        let stores = with_a_service_and_a_project().await;
        let service = weft_testkit::marketplace_store::starts(&stores, "svc_a").await;
        let config = MarketplaceBackupConfig {
            service: service.id.clone(),
            team: team(),
            place: BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap(),
            key: BackupKey::Own { access_key: "AKIAEXAMPLE".into(), sealed_secret: vec![1] },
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

/// A server says that the service runs in the moment somebody deletes it as one that never did: the delete waits for the
/// row, reads it again, and leaves it.
#[test]
fn a_service_that_starts_as_it_is_deleted_as_one_that_never_ran_stays() {
    use weft_domain::marketplace::ServiceStatus;
    run(async {
        let stores = with_a_service_and_a_project().await;
        let (service, on) = (ServiceId::parse("svc_a").unwrap(), ServerId::parse("srv_1").unwrap());
        let mut tx = stores.pool.begin().await.unwrap();
        let started = weft_testkit::marketplace_store::started();
        crate::marketplace_links::change(&mut tx, &team(), &service, &on, started).await.unwrap().unwrap();
        let of = stores.clone();
        let deleting = tokio::spawn(async move { of.delete(&team(), &db(), Deletes::NeverRan).await });
        while !deleting.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        tx.commit().await.unwrap();
        let refused = Err(MarketplaceStoreError::NotNow(ServiceStatus::Running));
        assert_eq!(deleting.await.unwrap(), refused);
        assert!(stores.find(&team(), &db()).await.unwrap().is_some());
    });
}

/// `ServiceOpsLastMC.must-fail-lingers.cfg`: a control plane of the release before ends a last backup beside this one. It knows
/// no mark and leaves it, and the next backup, which the schedule begins, ends as complete.
#[test]
fn a_mark_an_older_release_left_behind_deletes_nothing() {
    use weft_domain::marketplace::{Deletion, Dump, NewWork, Sha256Hex, WorkEnd};
    use weft_domain::{BackupId, BucketPlace, ServiceWorkId};
    use weft_ports::Finished;
    run(async {
        let stores = with_a_service_and_a_project().await;
        let service = weft_testkit::marketplace_store::starts(&stores, "svc_a").await;
        let work = |id: &str| ServiceWorkId::parse(id).unwrap();
        let place = || BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap();
        let begin = async |n: u64, last: bool| {
            let (id, now) = (BackupId::parse(&format!("bak_{n}")).unwrap(), Timestamp::from_millis(n));
            let record = Box::new(service.new_backup(id, place(), now));
            let new = if last {
                NewWork::LastBackup(record, Deletion { redeploy: true })
            } else {
                NewWork::Backup(record)
            };
            stores.begin(&team(), &db(), work(&format!("wrk_{n}")), new, now).await.unwrap().unwrap()
        };
        begin(1, true).await;
        // As that release writes where a service stands.
        let by_the_older = "UPDATE marketplace_services SET status = $1, detail = NULL, work = $2, work_backup = $3, \
                            work_until = $4 WHERE id = 'svc_a'";
        let write = async |status: &str, work: Option<&str>, backup: Option<&str>, until: Option<i64>| {
            let row = sqlx::query(by_the_older).bind(status).bind(work).bind(backup).bind(until);
            row.execute(&stores.pool).await.unwrap();
        };
        write("running", None, None, None).await;
        let marked = async || -> Option<String> {
            let row = sqlx::query_scalar("SELECT last_work FROM marketplace_services WHERE id = 'svc_a'");
            row.fetch_one(&stores.pool).await.unwrap()
        };
        assert_eq!(marked().await.as_deref(), Some("wrk_1"), "left behind");
        // It begins the next one too, and this release hears that it is done.
        write("backing_up", Some("wrk_2"), Some("bak_2"), Some(1_000)).await;
        assert_eq!(stores.find(&team(), &db()).await.unwrap().unwrap().work.unwrap().last, None);
        let dump = Dump { bytes: 9, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() };
        let done = async |n: u64| {
            let (end, now) = (WorkEnd::BackedUp(dump.clone()), Timestamp::from_millis(n));
            stores.finish(&team(), &db(), &work(&format!("wrk_{n}")), end, now).await.unwrap()
        };
        assert_eq!(done(2).await, Some(Finished::There(Box::new(service.clone()))));
        assert_eq!(marked().await, None, "this release takes it away");

        begin(3, true).await;
        write("running", None, None, None).await;
        begin(4, false).await;
        assert_eq!(done(4).await, Some(Finished::There(Box::new(service.clone()))));
        assert_eq!(stores.find(&team(), &db()).await.unwrap(), Some(service.clone()));

        // Nobody could restore from a backup that nothing is known of.
        let waits = begin(5, true).await;
        sqlx::query("DELETE FROM marketplace_backups WHERE id = 'bak_5'")
            .execute(&stores.pool)
            .await
            .unwrap();
        let (end, now) = (WorkEnd::BackedUp(dump.clone()), Timestamp::from_millis(5));
        assert!(stores.finish(&team(), &db(), &work("wrk_5"), end, now).await.is_err());
        assert_eq!(stores.find(&team(), &db()).await.unwrap(), Some(waits));
    });
}

/// A service whose backup is under way as its control plane is upgraded waits for no delete.
#[test]
fn an_upgrade_leaves_a_backup_from_before_the_last_of_nothing() {
    run(async {
        let url = empty().await;
        let pool = Connections::to(&url).await;
        crate::migrate::migrate_before(&pool, "last_backup").await;
        let before = "INSERT INTO marketplace_services (id, team, name, template, status, port, sealed_password, \
                      created_at, work, work_backup, work_until) VALUES ('svc_a', 'team_a', 'shop-db', 'neon', \
                      'backing_up', 5432, 'pw', 3, 'wrk_1', 'bak_1', 9)";
        sqlx::query(before).execute(&pool).await.unwrap();
        let stores = PgStores::connect(&url).await.unwrap();
        let work = stores.find(&team(), &db()).await.unwrap().unwrap().work.unwrap();
        assert_eq!((work.id.as_str(), work.last), ("wrk_1", None));
    });
}
