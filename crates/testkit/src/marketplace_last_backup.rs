//! The `MarketplaceStore` contract for a service that waits for its last backup to be deleted (`specs/tla/ServiceOps.tla`):
//! `weft_testkit::marketplace_last_backup_contract!(((services, variables, projects, activity, servers), guard))`, all of
//! them over one database.

use std::collections::BTreeSet;

use weft_domain::marketplace::{
    BackupKey, BackupRecord, BackupState, Deletion, MarketplaceBackupConfig, MarketplaceLink,
    MarketplaceService, NewWork, ServiceChange, ServiceStatus, WORK_LASTS, WorkEnd,
};
use weft_domain::{CronSchedule, EnvTarget, ServiceId, Timestamp};
use weft_ports::{
    ActivityStore, Deletes, EnvStore, Finished, GoneServices, MarketplaceStore, MarketplaceStoreError,
    ProjectStore, ScheduledBackups, ServerStore,
};

use crate::marketplace_links::{link, only, prj, values};
use crate::marketplace_room::{calls, holding};
use crate::marketplace_store::{name, service, started, starts, team};
use crate::marketplace_work::{at, backup, bak, dumped, work};
use crate::project_store::project;
use crate::server_store::{ours, server};

const DB: (&str, &str) = ("svc_db", "db");
const PRODUCTION: EnvTarget = EnvTarget::Production;

fn last_backup(id: &str, ms: u64, redeploy: bool) -> NewWork {
    NewWork::LastBackup(Box::new(backup(id, DB, ms)), Deletion { redeploy })
}

/// Where `of`'s backups go, and when it is backed up by itself.
fn bucket(of: &MarketplaceService, schedule: Option<&str>) -> MarketplaceBackupConfig {
    MarketplaceBackupConfig {
        service: of.id.clone(),
        team: ours(),
        place: backup("bak_any", DB, 1).place,
        key: BackupKey::Own { access_key: "AKIAEXAMPLE".into(), sealed_secret: vec![1] },
        schedule: schedule.map(|schedule| CronSchedule::parse(schedule).unwrap()),
        connected_at: at(1),
    }
}

/// `ours`'s `db`, which runs on `srv_1`, is linked to a project and has a bucket; and another team's of that name.
async fn begin(
    services: &impl MarketplaceStore,
    projects: &impl ProjectStore,
    servers: &impl ServerStore,
) -> MarketplaceService {
    calls(servers, "srv_1", &ours(), None, true).await;
    services.create(service("team_b", DB.1, "svc_theirs")).await.unwrap();
    services.create(holding(DB.1, "srv_1", 1)).await.unwrap();
    starts(services, DB.0).await;
    projects.create(project("prj_shop", "team_a", "shop")).await.unwrap();
    let linked = link(DB.0, only(PRODUCTION), b"url");
    let db = services.link(&ours(), &name(DB.1), linked).await.unwrap().unwrap().service;
    services.set_backup_config(bucket(&db, Some("* * * * *"))).await.unwrap();
    db
}

/// How the service stands, how many variables it wrote are there, whether it has its bucket, and what its server has to
/// remove.
type Stands = (Option<MarketplaceService>, usize, bool, Vec<ServiceId>);

async fn stands(services: &impl GoneServices, env: &impl EnvStore) -> Stands {
    let kept = services.find(&ours(), &name(DB.1)).await.unwrap();
    let bucket = services.backup_config(&ours(), &ServiceId::parse(DB.0).unwrap()).await.unwrap();
    let to_remove = services.to_remove(&ours(), &server("srv_1")).await.unwrap();
    (kept, values(env).await.len(), bucket.is_some(), to_remove)
}

/// Begins the last backup `bak_<n>`, the work `wrk_<n>`, at `n`.
async fn waits(services: &impl MarketplaceStore, n: u64) -> MarketplaceService {
    let last = last_backup(&format!("bak_{n}"), n, false);
    let begun = services.begin(&ours(), &name(DB.1), work(&format!("wrk_{n}")), last, at(n)).await;
    begun.unwrap().unwrap()
}

/// The server says at `now` how the work `id` ended.
async fn ends(services: &impl MarketplaceStore, id: &str, end: WorkEnd, now: Timestamp) -> Option<Finished> {
    services.finish(&ours(), &name(DB.1), &work(id), end, now).await.unwrap()
}

fn no_space() -> WorkEnd {
    WorkEnd::Failed("no space".to_owned())
}

pub async fn a_service_that_waits_for_its_last_backup_is_as_it_was(
    (services, env, projects, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    let was = begin(services, projects, servers).await;
    let begun = waits(services, 5).await;
    let detail = Some("deleted once this last backup is complete".to_owned());
    let (status, work_in_hand) = (ServiceStatus::BackingUp, begun.work.clone());
    assert_eq!(begun, MarketplaceService { status, detail, work: work_in_hand, ..was });
    for other in [NewWork::Backup(Box::new(backup("bak_6", DB, 6))), NewWork::Restore(bak("bak_5"))] {
        let refused = services.begin(&ours(), &begun.name, work("wrk_6"), other, at(6)).await;
        assert_eq!(refused, Err(MarketplaceStoreError::NotNow(status)));
    }
    let theirs = services.finish(&team("team_b"), &begun.name, &work("wrk_5"), dumped(), at(7)).await;
    assert_eq!(theirs, Ok(None));
    assert_eq!(stands(services, env).await, (Some(begun), 1, true, vec![]));
}

/// `GoneIsBackedUp`: all of it goes in the step that keeps the backup as complete.
pub async fn a_service_goes_as_its_last_backup_is_complete(
    (services, env, projects, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    let was = begin(services, projects, servers).await;
    waits(services, 5).await;
    let gone = ends(services, "wrk_5", dumped(), at(8)).await;
    let taken = BTreeSet::from([MarketplaceLink { project: prj("prj_shop"), target: PRODUCTION }]);
    assert_eq!(gone, Some(Finished::Deleted { taken, deletion: Deletion { redeploy: false } }));
    assert_eq!(stands(services, env).await, (None, 0, false, vec![was.id]));
    let WorkEnd::BackedUp(dump) = dumped() else { unreachable!() };
    let state = BackupState::Complete { dump, at: at(8) };
    let complete = BackupRecord { state, ..backup("bak_5", DB, 5) };
    assert_eq!(services.backups_of_deleted(&ours(), &was.template).await, Ok(vec![complete]));
    assert!(services.find(&team("team_b"), &was.name).await.unwrap().is_some(), "another team's");
}

/// Its server says that it failed, and then too late that it is done.
pub async fn a_service_stays_when_its_last_backup_fails(
    (services, env, projects, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    let was = begin(services, projects, servers).await;
    waits(services, 5).await;
    let detail = Some("not deleted, as its last backup failed: no space".to_owned());
    let stays = MarketplaceService { detail, ..was };
    let failed = ends(services, "wrk_5", no_space(), at(6)).await;
    assert_eq!(failed, Some(Finished::There(Box::new(stays.clone()))));
    assert_eq!(ends(services, "wrk_5", dumped(), at(7)).await, None);
    assert_eq!(stands(services, env).await, (Some(stays), 1, true, vec![]));
}

/// Its server says nothing in time, and then that it is done.
pub async fn a_service_stays_when_its_last_backup_takes_too_long(
    (services, env, projects, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    let was = begin(services, projects, servers).await;
    waits(services, 5).await;
    let over = at(5).plus(WORK_LASTS);
    assert_eq!(ends(services, "wrk_5", dumped(), over).await, None);
    // A look, in a minute that begins no backup.
    let id = (work("wrk_6"), bak("bak_6"));
    services.set_backup_config(bucket(&was, None)).await.unwrap();
    assert_eq!(services.take_turn(&ours(), &was.name, id, over).await, Ok(None));
    let (kept, variables, bucket, to_remove) = stands(services, env).await;
    let detail = kept.as_ref().and_then(|kept| kept.detail.clone());
    assert!(detail.as_ref().is_some_and(|said| said.starts_with("not deleted, as its last")), "{detail:?}");
    assert_eq!((kept, variables, bucket), (Some(MarketplaceService { detail, ..was }), 1, true));
    assert_eq!(to_remove, []);
}

/// `GoneByItsLast` (`must-fail-lingers`).
pub async fn a_backup_after_a_last_one_that_failed_deletes_nothing(
    (services, env, projects, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    let was = begin(services, projects, servers).await;
    waits(services, 5).await;
    ends(services, "wrk_5", no_space(), at(6)).await.unwrap();
    let begun = services.take_turn(&ours(), &was.name, (work("wrk_7"), bak("bak_7")), at(60_000)).await;
    assert!(begun.unwrap().is_some_and(|begun| begun.scheduled));
    let ended = ends(services, "wrk_7", dumped(), at(60_001)).await;
    assert_eq!(ended, Some(Finished::There(Box::new(was.clone()))));
    assert_eq!(stands(services, env).await, (Some(was), 1, true, vec![]));
}

/// Each end of a last backup, said twice, is one entry, with the backup's id.
pub async fn what_became_of_a_last_backup_is_told_once(
    (services, _, projects, activity, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    begin(services, projects, servers).await;
    for (n, end, done) in [(5, no_space(), false), (7, dumped(), true)] {
        waits(services, n).await;
        let id = format!("wrk_{n}");
        assert!(ends(services, &id, end.clone(), at(n + 1)).await.is_some());
        assert_eq!(ends(services, &id, end, at(n + 1)).await, None);
        let told = activity.recent(&ours(), 10).await.unwrap();
        assert_eq!(told.len(), if done { 2 } else { 1 }, "{told:?}");
        assert_eq!((told[0].done, told[0].at), (done, at(n + 1)));
        assert!(told[0].what.contains(DB.1) && told[0].why.contains(&format!("bak_{n}")), "{told:?}");
    }
}

/// `must-fail-adopts`: a backup under way may have begun before the last thing was written.
pub async fn a_delete_takes_no_backup_that_is_under_way_for_the_last_one(
    (services, _, projects, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    let was = begin(services, projects, servers).await;
    let first = NewWork::Backup(Box::new(backup("bak_1", DB, 5)));
    let begun = services.begin(&ours(), &was.name, work("wrk_1"), first, at(5)).await.unwrap();
    let refused =
        services.begin(&ours(), &was.name, work("wrk_2"), last_backup("bak_2", 6, true), at(6)).await;
    assert_eq!(refused, Err(MarketplaceStoreError::NotNow(ServiceStatus::BackingUp)));
    assert_eq!(services.find(&ours(), &was.name).await.unwrap(), begun);
    assert_eq!(services.find_backup(&ours(), &bak("bak_2")).await, Ok(None));
    let ended = ends(services, "wrk_1", dumped(), at(7)).await;
    assert_eq!(ended, Some(Finished::There(Box::new(was))));
}

/// `ours`'s `named` on `srv_1`, once its server said each of `words` of it.
async fn said_of(
    services: &impl MarketplaceStore,
    named: &str,
    words: &[ServiceChange],
) -> MarketplaceService {
    let new = holding(named, "srv_1", 1);
    services.create(new.clone()).await.unwrap();
    for word in words {
        services.change(&ours(), &new.id, &server("srv_1"), word.clone()).await.unwrap().unwrap();
    }
    new
}

pub async fn a_service_that_never_ran_is_deleted_as_one(
    (services, _, _, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    let failed = ServiceChange::Failed("no such image".to_owned());
    for (named, words) in [("asked", vec![]), ("failed", vec![failed])] {
        let new = said_of(services, named, &words).await;
        assert_eq!(services.delete(&team("team_b"), &new.name, Deletes::NeverRan).await, Ok(None));
        let gone = services.delete(&ours(), &new.name, Deletes::NeverRan).await;
        assert_eq!(gone, Ok(Some(BTreeSet::new())), "{named}");
        assert_eq!(services.find(&ours(), &new.name).await, Ok(None));
    }
}

/// One that runs, one that stopped, and one that a restore left failed, with the port of the time it ran.
pub async fn a_service_that_ran_is_not_deleted_as_one_that_never_did(
    (services, _, _, _, servers): &(
        impl GoneServices + ScheduledBackups,
        impl EnvStore,
        impl ProjectStore,
        impl ActivityStore,
        impl ServerStore,
    ),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    let stopped = ServiceChange::Stopped("it ended".to_owned());
    said_of(services, DB.1, &[started()]).await;
    said_of(services, "stopped", &[started(), stopped]).await;
    said_of(services, "runs", &[started()]).await;
    let restore = NewWork::Restore(bak("bak_1"));
    services.begin(&ours(), &name(DB.1), work("wrk_1"), restore, at(5)).await.unwrap().unwrap();
    ends(services, "wrk_1", no_space(), at(6)).await.unwrap();
    use ServiceStatus::{Failed, Running, Stopped};
    for (named, status) in [("runs", Running), ("stopped", Stopped), (DB.1, Failed)] {
        let refused = services.delete(&ours(), &name(named), Deletes::NeverRan).await;
        assert_eq!(refused, Err(MarketplaceStoreError::NotNow(status)));
        assert!(services.find(&ours(), &name(named)).await.unwrap().is_some());
        assert!(services.delete(&ours(), &name(named), Deletes::Any).await.unwrap().is_some());
    }
}

#[macro_export]
macro_rules! marketplace_last_backup_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_last_backup_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__marketplace_last_backup_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod marketplace_last_backup_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__marketplace_last_backup_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __marketplace_last_backup_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(marketplace_last_backup; $($how)+;
            a_service_that_waits_for_its_last_backup_is_as_it_was,
            a_service_goes_as_its_last_backup_is_complete,
            a_service_stays_when_its_last_backup_fails,
            a_service_stays_when_its_last_backup_takes_too_long,
            a_backup_after_a_last_one_that_failed_deletes_nothing,
            what_became_of_a_last_backup_is_told_once,
            a_delete_takes_no_backup_that_is_under_way_for_the_last_one,
            a_service_that_never_ran_is_deleted_as_one,
            a_service_that_ran_is_not_deleted_as_one_that_never_did);
    };
}
