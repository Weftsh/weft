//! A delete that waits for one last backup (decision 2165; `specs/tla/ServiceOps.tla`), from being asked for to either of
//! its two ends. Each `marketplace()` here is a control plane that has just started: what it knows is in the stores.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use weft_domain::marketplace::{
    BackupRecord, BackupState, MarketplaceService, ServiceChange, ServiceStatus, WORK_LASTS, WorkEnd,
};
use weft_domain::{Activity, EnvTarget, ServerId, Timestamp};
use weft_ports::{ActivityStore, Clock, GoneServices, MarketplaceStore};
use weft_testkit::block_on;

use super::super::{
    Deleted, GoneByItsLast, HowToDelete, LastBackup, MarketplaceError, SaidOfService, WordOnService, WorkDoes,
};
use super::backups::{bucket, dumped, found, told, work_of};
use super::{AT_ONCE, WOULD, World, team};

const PLAIN: HowToDelete = HowToDelete { without_backup: false, no_redeploy: false, dry_run: false };
const WAITS: &str = "deleted once this last backup is complete";

fn srv_1() -> ServerId {
    ServerId::parse("srv_1").unwrap()
}

/// `shop-db` runs, has a bucket and is linked to `shop`.
fn world() -> World {
    let world = super::backups::world();
    world.seed_shop();
    block_on(world.marketplace().link(&team(), "shop-db", "shop", None, false)).unwrap();
    world
}

fn delete(world: &World, how: HowToDelete) -> Result<Option<Deleted>, MarketplaceError> {
    block_on(world.marketplace().delete(&team(), "shop-db", how))
}

/// Asks for a delete, and answers the backup it begins.
fn begun(world: &World, how: HowToDelete) -> BackupRecord {
    let asked = delete(world, how).unwrap().unwrap();
    let Some(LastBackup::Begun(record)) = asked.first.clone() else { panic!("{asked:?}") };
    assert_eq!(asked, Deleted { first: asked.first.clone(), ..Deleted::default() }, "nothing has gone yet");
    record
}

/// `srv_1` says that `work` on `service` ended so, and that it stopped: which services went, for their projects to be deployed again.
fn says(world: &World, service: &MarketplaceService, end: WorkEnd) -> Vec<GoneByItsLast> {
    let stands = SaidOfService::Stands(ServiceChange::Stopped("it ended".to_owned()));
    let ended = service.work.as_ref().map(|work| (work.id.clone(), end));
    let words = BTreeMap::from([(service.id.clone(), WordOnService { stands: Some(stands), ended })]);
    let gone = Mutex::new(Vec::new());
    let keep = |one| gone.lock().unwrap().push(one);
    block_on(world.marketplace().heard(&team(), &srv_1(), words, &keep)).unwrap();
    gone.into_inner().unwrap()
}

fn is_there(world: &World) -> bool {
    match block_on(world.marketplace().show(&team(), "shop-db")) {
        Ok(shown) => {
            assert_eq!(shown.projects.len(), 1, "it keeps its links");
            assert_eq!(variables(world), 1, "and its variables");
            assert_eq!(to_remove(world), 0, "and its server its data");
            true
        }
        Err(MarketplaceError::NoService(_)) => false,
        Err(error) => panic!("{error}"),
    }
}

fn variables(world: &World) -> usize {
    let vars = crate::EnvVars { store: &world.env, sealer: &world.sealer, clock: &world.clock };
    let shop = block_on(world.projects_api().get(&team(), "shop")).unwrap();
    block_on(vars.values(&shop.id, EnvTarget::Production)).unwrap().len()
}

fn to_remove(world: &World) -> usize {
    block_on(world.services.to_remove(&team(), &srv_1())).unwrap().len()
}

fn log(world: &World) -> Vec<Activity> {
    block_on(world.activity.recent(&team(), 10)).unwrap()
}

/// It went, and its last backup is complete.
fn went(world: &World, last: &BackupRecord) {
    assert!(!is_there(world));
    assert_eq!((variables(world), to_remove(world)), (0, 1));
    let kept = block_on(world.services.find_backup(&team(), &last.id)).unwrap().unwrap();
    assert!(matches!(kept.state, BackupState::Complete { .. }), "{kept:?}");
    let [entry] = &log(world)[..] else { panic!("{:?}", log(world)) };
    assert_eq!((entry.what.as_str(), entry.done), ("deleted the marketplace service shop-db", true));
}

/// It is there, runs, and says why it was not deleted.
fn stays(world: &World, why: &str) {
    assert!(is_there(world));
    let shown = block_on(world.marketplace().show(&team(), "shop-db")).unwrap().service;
    assert_eq!(shown.status, ServiceStatus::Running);
    let detail = shown.detail.unwrap();
    assert!(
        detail.starts_with("not deleted, as its last backup failed: ") && detail.contains(why),
        "{detail}"
    );
}

#[test]
fn a_service_that_runs_is_as_it_was_until_its_last_backup_is_complete_and_asking_again_begins_no_second() {
    let world = world();
    let last = begun(&world, PLAIN);
    assert_eq!((last.place.bucket.as_str(), &last.state), ("backups", &BackupState::Pending));
    assert!(is_there(&world));
    let shown = found(&world, "shop-db");
    assert_eq!((shown.status, shown.detail.as_deref()), (ServiceStatus::BackingUp, Some(WAITS)));

    for how in [PLAIN, HowToDelete { no_redeploy: true, ..PLAIN }] {
        let again = delete(&world, how).unwrap().unwrap();
        assert_eq!(again.first, Some(LastBackup::UnderWay(last.clone())));
    }
    assert_eq!(block_on(world.marketplace().list_backups(&team(), "shop-db")).unwrap().len(), 1);

    let [gone] = &says(&world, &found(&world, "shop-db"), dumped())[..] else { panic!("one went") };
    let projects: Vec<_> = gone.projects.iter().map(|(project, _)| project.name.as_str()).collect();
    assert_eq!((gone.service.as_str(), projects), ("shop-db", vec!["shop"]), "as the first one asked");
    went(&world, &last);
    assert_eq!(delete(&world, PLAIN), Ok(None));
}

#[test]
fn a_delete_without_a_backup_does_not_wait_for_the_last_one_under_way() {
    let world = world();
    begun(&world, PLAIN);
    let work = found(&world, "shop-db");
    let gone = delete(&world, AT_ONCE).unwrap().unwrap();
    assert_eq!((gone.projects.len(), gone.loses.is_some(), gone.first), (1, true, None));
    assert_eq!((is_there(&world), variables(&world)), (false, 0));
    assert_eq!(says(&world, &work, dumped()), [], "late");
}

#[test]
fn a_service_deleted_with_no_redeploy_goes_and_nothing_is_deployed_again() {
    let world = world();
    let last = begun(&world, HowToDelete { no_redeploy: true, ..PLAIN });
    assert_eq!(says(&world, &found(&world, "shop-db"), dumped()), []);
    went(&world, &last);
}

#[test]
fn a_service_whose_last_backup_does_not_end_well_stays_with_all_it_has() {
    type Ends = fn(&World);
    let failed: Ends = |world| {
        assert_eq!(says(world, &found(world, "shop-db"), WorkEnd::Failed("no space".to_owned())), []);
        // Its server said besides that it stopped, and then that it runs again.
        assert_eq!(found(world, "shop-db").status, ServiceStatus::Stopped);
    };
    let too_long: Ends = |world| world.clock.advance(WORK_LASTS);
    let no_key: Ends = |world| {
        super::backups::loses_its_key(world);
        assert_eq!(told(world), None);
    };
    for (ends, why) in [(too_long, "did not say it ended"), (no_key, "no longer opens")] {
        let world = world();
        begun(&world, PLAIN);
        let work = found(&world, "shop-db");
        ends(&world);
        stays(&world, why);
        assert_eq!(says(&world, &work, dumped()), [], "too late");
        assert!(is_there(&world));
        world.srv_1_calls();
    }
    let world = world();
    begun(&world, PLAIN);
    failed(&world);
    assert!(is_there(&world));
    let [entry] = &log(&world)[..] else { panic!("{:?}", log(&world)) };
    assert_eq!((entry.what.as_str(), entry.done), ("did not delete the marketplace service shop-db", false));
    assert!(entry.why.ends_with("failed: no space"), "{}", entry.why);
}

/// Each is one control plane that stops after what it did, and another that goes on from the stores.
#[test]
fn a_control_plane_that_stops_after_the_delete_was_asked_for_hands_the_backup_out_once_it_is_back() {
    let world = world();
    let last = begun(&world, PLAIN);
    let handed = told(&world).expect("the last backup");
    assert_eq!((&handed.id, &handed.object), (&work_of(&world, "shop-db"), &last.object_key));
    assert!(is_there(&world));
}

#[test]
fn a_control_plane_that_stops_after_it_handed_the_backup_out_hands_out_the_same_and_keeps_its_end() {
    let world = world();
    let last = begun(&world, PLAIN);
    let handed = told(&world);
    assert_eq!(told(&world), handed);
    assert_eq!(says(&world, &found(&world, "shop-db"), dumped()).len(), 1);
    went(&world, &last);
}

#[test]
fn a_control_plane_that_stops_after_the_service_went_tells_its_server_to_remove_it_and_deletes_nothing_twice()
{
    let world = world();
    let last = begun(&world, PLAIN);
    let work = found(&world, "shop-db");
    assert_eq!(says(&world, &work, dumped()).len(), 1);
    // The answer was lost with it, so its server says it again.
    assert_eq!(says(&world, &work, dumped()), []);
    let told = block_on(world.marketplace().on_server(&team(), &srv_1())).unwrap();
    assert_eq!((told.to_run.len(), &told.deleted[..]), (0, &[work.id][..]));
    went(&world, &last);
}

#[test]
fn a_control_plane_that_was_away_past_the_end_of_the_backup_leaves_the_service_there() {
    let world = world();
    begun(&world, PLAIN);
    told(&world).expect("the last backup");
    world.clock.advance(WORK_LASTS + Duration::from_secs(1));
    assert_eq!(told(&world), None);
    stays(&world, "did not say it ended");
    // And it can be asked for again.
    world.srv_1_calls();
    let second = begun(&world, PLAIN);
    says(&world, &found(&world, "shop-db"), dumped());
    assert!(!is_there(&world));
    assert!(block_on(world.services.find_backup(&team(), &second.id)).unwrap().is_some());
}

/// Read as it was a moment ago, and judged by the store as it stands: it started since, or somebody else asked first.
#[test]
fn what_is_read_too_early_deletes_nothing_and_begins_no_second_backup() {
    let world = world();
    let runs = found(&world, "shop-db");
    let starting = MarketplaceService { status: ServiceStatus::Provisioning, port: None, ..runs.clone() };
    let asked = |read: &MarketplaceService| {
        block_on(world.marketplace().goes(&team(), read.clone(), PLAIN)).map(|did| did.first)
    };
    let Ok(Some(LastBackup::Begun(last))) = asked(&starting) else { panic!("it runs, so it is backed up") };
    assert!(is_there(&world));
    for read in [&runs, &starting] {
        assert_eq!(asked(read), Ok(Some(LastBackup::UnderWay(last.clone()))));
    }

    let bare = World::new();
    let runs = bare.seed_neon_service("shop-db");
    let starting = MarketplaceService { status: ServiceStatus::Provisioning, port: None, ..runs };
    let refused = block_on(bare.marketplace().goes(&team(), starting, PLAIN)).unwrap_err();
    assert!(refused.to_string().contains("it has no bucket for its backups"), "{refused}");
    found(&bare, "shop-db");
}

/// A backup that somebody else asked for may have read the database before the last thing was written to it.
#[test]
fn a_backup_that_begins_as_a_delete_is_asked_for_is_not_taken_for_the_last() {
    let world = world();
    let runs = found(&world, "shop-db");
    block_on(world.marketplace().backup(&team(), "shop-db")).unwrap();
    let refused = block_on(world.marketplace().goes(&team(), runs, PLAIN)).unwrap_err();
    assert_eq!(refused.to_string(), "shop-db is being backed up: try again once that ends");
    assert_eq!(says(&world, &found(&world, "shop-db"), dumped()), []);
    assert!(is_there(&world));
}

#[test]
fn a_service_whose_server_is_offline_is_refused_with_since_when() {
    let world = world();
    let called = Timestamp::from_millis(1_798_426_800_000);
    world.clock.advance(called.since(world.clock.now()));
    world.srv_1_calls();
    world.clock.advance(Duration::from_secs(3_600));
    for dry_run in [true, false] {
        let refused = delete(&world, HowToDelete { dry_run, ..PLAIN }).unwrap_err().to_string();
        assert_eq!(
            refused,
            "shop-db is not deleted, as it cannot be backed up first: its server srv_1 is offline, and nothing was heard \
             of it since 2026-12-28 03:00 UTC. Wait until it calls again. To delete it all the same: `weft marketplace \
             delete shop-db --without-backup`. It has no complete backup, so all it holds is lost."
        );
    }
    assert!(is_there(&world));
    world.srv_1_calls();
    begun(&world, PLAIN);
    // One under way is answered as before, wherever its server is.
    world.clock.advance(Duration::from_secs(3_600));
    assert!(matches!(delete(&world, PLAIN).unwrap().unwrap().first, Some(LastBackup::UnderWay(_))));
}

#[test]
fn a_dry_run_says_which_bucket_the_last_backup_goes_to_and_begins_none() {
    let world = world();
    let would = delete(&world, HowToDelete { dry_run: true, ..PLAIN }).unwrap().unwrap();
    let Some(LastBackup::Would(place)) = &would.first else { panic!("{would:?}") };
    assert_eq!((place.bucket.as_str(), would.projects.len(), would.loses), ("backups", 1, None));
    assert_eq!(delete(&world, WOULD).unwrap().unwrap().first, None, "without one");
    assert_eq!(found(&world, "shop-db").work, None);
    let last = begun(&world, PLAIN);
    let would = delete(&world, HowToDelete { dry_run: true, ..PLAIN }).unwrap().unwrap();
    assert_eq!((would.first, would.projects.len()), (Some(LastBackup::UnderWay(last)), 1));
}

#[test]
fn the_last_backup_of_a_service_that_went_is_restored_into_another_of_its_app() {
    let world = world();
    let last = begun(&world, PLAIN);
    says(&world, &found(&world, "shop-db"), dumped());
    world.seed_neon_service("shop-db-2");
    let m = world.marketplace();
    block_on(m.configure_backup(&world.buckets, &team(), "shop-db-2", bucket("backups"))).unwrap();
    let listed = block_on(m.list_backups(&team(), "shop-db-2")).unwrap();
    assert_eq!(listed.iter().map(|record| &record.id).collect::<Vec<_>>(), [&last.id]);
    block_on(m.restore(&team(), "shop-db-2", last.id.as_str())).unwrap();
    let work = block_on(m.on_server(&team(), &srv_1())).unwrap().to_run.remove(0).work.expect("a restore");
    assert!(matches!(work.does, WorkDoes::Restore(..)) && work.object == last.object_key);
}
