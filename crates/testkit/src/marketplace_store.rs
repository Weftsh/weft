//! The `MarketplaceStore` contract: `weft_testkit::marketplace_store_contract!((store, guard))`.

use weft_domain::marketplace::{
    BackupKey, BackupsTo, MAX_SERVICES, MarketplaceBackupConfig, MarketplaceName, MarketplaceService,
    ServiceChange, ServiceStatus, TemplateId,
};
use weft_domain::{BucketPlace, CronSchedule, ServiceId, Standing, TeamId, Timestamp};
use weft_ports::{Deletes, GoneServices, MarketplaceStore, MarketplaceStoreError, ServerStore};

use crate::marketplace_room::{calls, holding};
use crate::server_store::{ours, server};

pub(crate) fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

pub(crate) fn name(name: &str) -> MarketplaceName {
    MarketplaceName::parse(name).unwrap()
}

pub fn service(team_id: &str, service_name: &str, id: &str) -> MarketplaceService {
    MarketplaceService {
        id: ServiceId::parse(id).unwrap(),
        team: team(team_id),
        name: name(service_name),
        template: TemplateId::parse("neon").unwrap(),
        status: ServiceStatus::Provisioning,
        server: None,
        image: None,
        memory_mb: None,
        port: None,
        work: None,
        sealed_password: vec![9, 9, 9],
        links: Default::default(),
        created_at: Timestamp::from_millis(1),
        detail: None,
    }
}

pub async fn keeps_each_teams_services_apart_by_name(store: &impl MarketplaceStore) {
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    store.create(service("team_a", "cache", "svc_a2")).await.unwrap();
    store.create(service("team_b", "shop-db", "svc_b1")).await.unwrap();
    let names: Vec<String> =
        store.of_team(&team("team_a")).await.unwrap().iter().map(|s| s.name.to_string()).collect();
    assert_eq!(names, ["cache", "shop-db"]);
    assert_eq!(
        store.find(&team("team_a"), &name("shop-db")).await.unwrap().map(|s| s.id.to_string()),
        Some("svc_a1".into())
    );
    assert!(store.find(&team("team_c"), &name("shop-db")).await.unwrap().is_none());
}

pub async fn refuses_a_name_the_team_has_and_a_service_past_its_limit(store: &impl MarketplaceStore) {
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    assert_eq!(
        store.create(service("team_a", "shop-db", "svc_dup")).await,
        Err(MarketplaceStoreError::NameTaken(name("shop-db")))
    );
    for n in 1..MAX_SERVICES {
        store.create(service("team_a", &format!("svc-{n}"), &format!("svc_x{n}"))).await.unwrap();
    }
    assert_eq!(
        store.create(service("team_a", "one-more", "svc_over")).await,
        Err(MarketplaceStoreError::TooMany)
    );
    let taken = store.create(service("team_a", "shop-db", "svc_dup")).await;
    assert_eq!(taken, Err(MarketplaceStoreError::NameTaken(name("shop-db"))), "the name, whatever the count");
    assert_eq!(store.of_team(&team("team_a")).await.unwrap().len(), MAX_SERVICES);
    store.create(service("team_b", "one-more", "svc_b_ok")).await.unwrap();
}

/// Its server runs it.
pub fn started() -> ServiceChange {
    ServiceChange::Started { port: 5432 }
}

fn id(id: &str) -> ServiceId {
    ServiceId::parse(id).unwrap()
}

/// `srv_1` says that it runs `team_a`'s service `service_id`.
pub async fn starts(store: &impl MarketplaceStore, service_id: &str) -> MarketplaceService {
    let said = store.change(&team("team_a"), &id(service_id), &server("srv_1"), started()).await;
    said.unwrap().unwrap()
}

pub async fn changes_a_service_as_it_is_held(store: &impl MarketplaceStore) {
    let (ours, theirs, db) = (team("team_a"), team("team_b"), name("shop-db"));
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    let running = starts(store, "svc_a1").await;
    assert_eq!((running.status, running.port), (ServiceStatus::Running, Some(5432)));
    let (service, on) = (id("svc_a1"), server("srv_1"));
    let stopped = || ServiceChange::Stopped("it ended with 137".to_owned());
    assert_eq!(store.change(&theirs, &service, &on, stopped()).await, Ok(None));
    assert_eq!(store.change(&ours, &service, &server("srv_2"), stopped()).await, Ok(None), "not on it");
    let progress = || ServiceChange::Progress("fetching its image".to_owned());
    for not_now in [started(), progress()] {
        let refused = store.change(&ours, &service, &on, not_now).await;
        assert_eq!(refused, Err(MarketplaceStoreError::NotNow(ServiceStatus::Running)), "it runs already");
    }
    assert_eq!(store.find(&ours, &db).await.unwrap(), Some(running));

    for (said, detail) in [(stopped(), "it ended with 137"), (progress(), "fetching its image")] {
        let kept = store.change(&ours, &service, &on, said).await.unwrap().unwrap();
        assert_eq!((kept.status, kept.detail.as_deref()), (ServiceStatus::Stopped, Some(detail)));
        assert_eq!(store.find(&ours, &db).await.unwrap(), Some(kept));
    }
    assert_eq!(starts(store, "svc_a1").await.detail, None);
}

/// A service by its id, and its bucket's key, are its own team's to read, change and take away.
pub async fn keeps_a_services_id_and_bucket_to_its_team(store: &impl MarketplaceStore) {
    let (ours, theirs, id) = (team("team_a"), team("team_b"), ServiceId::parse("svc_a1").unwrap());
    let db = service("team_a", "shop-db", "svc_a1");
    store.create(db.clone()).await.unwrap();
    assert_eq!(store.find_id(&ours, &id).await, Ok(Some(db)));
    assert_eq!(store.find_id(&theirs, &id).await, Ok(None));

    assert_eq!(store.backup_config(&ours, &id).await, Ok(None));
    let config = |bucket: &str| MarketplaceBackupConfig {
        service: id.clone(),
        team: ours.clone(),
        place: BucketPlace::parse("https://s3.example.com", "eu-central-1", bucket, None).unwrap(),
        key: BackupKey::Own { access_key: "AKIAEXAMPLE".to_owned(), sealed_secret: vec![1, 2, 3] },
        schedule: Some(CronSchedule::parse("0 4 * * *").unwrap()),
        connected_at: Timestamp::from_millis(2),
    };
    store.set_backup_config(config("first")).await.unwrap();
    store.set_backup_config(config("second")).await.unwrap();
    assert_eq!(
        store.backup_config(&ours, &id).await,
        Ok(Some(config("second"))),
        "one a service, the last one set"
    );
    assert_eq!(store.backups_to(&ours).await, Ok([(id.clone(), BackupsTo::from(&config("second")))].into()));

    goes_by_the_teams_key_and_by_its_own_again(store, config("third")).await;

    no_backup_config_for(store, &theirs, &id).await;
    assert_eq!(store.clear_backup_config(&ours, &id).await, Ok(true));
    assert_eq!(store.backup_config(&ours, &id).await, Ok(None));
}

async fn goes_by_the_teams_key_and_by_its_own_again(
    store: &impl MarketplaceStore,
    own: MarketplaceBackupConfig,
) {
    let (team, id) = (&own.team, &own.service);
    let teams = MarketplaceBackupConfig {
        key: BackupKey::Teams { sealed_nothing: vec![4, 5] },
        schedule: None,
        ..own.clone()
    };
    store.set_backup_config(teams.clone()).await.unwrap();
    assert_eq!(store.backup_config(team, id).await, Ok(Some(teams)));
    let to = BackupsTo { place: own.place.clone(), own_bucket: true, schedule: None };
    assert_eq!(store.backups_to(team).await, Ok([(id.clone(), to)].into()));
    store.set_backup_config(own.clone()).await.unwrap();
    assert_eq!(store.backup_config(team, id).await, Ok(Some(own.clone())));
}

/// What a team is told of the bucket of a service that is not its own: that there is none, to read or to take away.
async fn no_backup_config_for(store: &impl MarketplaceStore, theirs: &TeamId, id: &ServiceId) {
    assert_eq!(store.backup_config(theirs, id).await, Ok(None));
    assert_eq!(store.backups_to(theirs).await, Ok(Default::default()));
    assert_eq!(store.clear_backup_config(theirs, id).await, Ok(false));
}

pub async fn deletes_only_the_teams_own_service(store: &impl MarketplaceStore) {
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    store.create(service("team_b", "shop-db", "svc_b1")).await.unwrap();
    assert_eq!(
        store.delete(&team("team_a"), &name("shop-db"), Deletes::Any).await.unwrap(),
        Some(Default::default())
    );
    assert_eq!(store.delete(&team("team_a"), &name("shop-db"), Deletes::Any).await.unwrap(), None);
    assert!(store.find(&team("team_b"), &name("shop-db")).await.unwrap().is_some());
}

/// A service's row is keyed by the service alone: where its backups go, and with what key, stays its own team's.
pub async fn another_teams_backup_config_does_not_take_over_the_services(store: &impl MarketplaceStore) {
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    let config = |of: &str, bucket: &str| MarketplaceBackupConfig {
        service: ServiceId::parse("svc_a1").unwrap(),
        team: team(of),
        place: BucketPlace {
            endpoint: "https://s3.example.com".to_owned(),
            region: "auto".to_owned(),
            bucket: bucket.to_owned(),
            prefix: String::new(),
        },
        key: BackupKey::Own { access_key: "AKIA".to_owned(), sealed_secret: vec![1, 2, 3] },
        schedule: None,
        connected_at: Timestamp::from_millis(1),
    };
    store.set_backup_config(config("team_a", "ours")).await.unwrap();
    store.set_backup_config(config("team_b", "theirs")).await.unwrap();
    let service = ServiceId::parse("svc_a1").unwrap();
    assert_eq!(store.backup_config(&team("team_a"), &service).await.unwrap(), Some(config("team_a", "ours")));
    assert!(store.backups_to(&team("team_b")).await.unwrap().is_empty());
    store.set_backup_config(config("team_a", "moved")).await.unwrap();
    assert_eq!(
        store.backup_config(&team("team_a"), &service).await.unwrap(),
        Some(config("team_a", "moved"))
    );
}

/// What `srv_1` has yet to remove of `ours`'s.
async fn left_on_srv_1(services: &impl GoneServices) -> Vec<ServiceId> {
    services.to_remove(&ours(), &server("srv_1")).await.unwrap()
}

/// `ForgottenIsGone` and `KeepsDataOfWhatIsKept` in `specs/tla/ServiceRuns.tla` (`must-fail-forgets`): a server is told to
/// remove what was deleted and nothing else, until it says itself that it did.
pub async fn a_deleted_service_is_remembered_until_its_own_server_says_that_it_is_gone(
    (services, servers): &(impl GoneServices, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    for named in ["db", "kept"] {
        services.create(holding(named, "srv_1", 1)).await.unwrap();
    }
    assert_eq!(left_on_srv_1(services).await, [], "neither is deleted");
    services.delete(&ours(), &name("db"), Deletes::Any).await.unwrap().unwrap();
    assert_eq!(left_on_srv_1(services).await, [id("svc_db")]);
    assert_eq!(services.removed(&ours(), &server("srv_1"), &id("svc_kept")).await, Ok(false));
    assert_eq!(services.removed(&ours(), &server("srv_1"), &id("svc_db")).await, Ok(true));
    assert_eq!(left_on_srv_1(services).await, []);
    assert_eq!(services.removed(&ours(), &server("srv_1"), &id("svc_db")).await, Ok(false), "said twice");
    assert!(services.find(&ours(), &name("kept")).await.unwrap().is_some());
}

/// Neither another server of the team's nor another team is told of it, and the word of neither forgets it.
pub async fn another_servers_word_on_a_deleted_service_changes_nothing(
    (services, servers): &(impl GoneServices, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    calls(servers, "srv_2", &ours(), None, true).await;
    services.create(holding("db", "srv_1", 1)).await.unwrap();
    services.delete(&ours(), &name("db"), Deletes::Any).await.unwrap().unwrap();
    for (of, on) in [(ours(), "srv_2"), (team("team_b"), "srv_1")] {
        assert_eq!(services.to_remove(&of, &server(on)).await, Ok(vec![]), "{of} {on}");
        assert_eq!(services.removed(&of, &server(on), &id("svc_db")).await, Ok(false), "{of} {on}");
    }
    assert_eq!(left_on_srv_1(services).await, [id("svc_db")]);
}

/// `DeletedStaysDeleted` (`must-fail-writes`): its name is free at once, and no late word is on the next of that name.
pub async fn a_word_on_a_deleted_service_writes_nothing(
    (services, servers): &(impl GoneServices, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    services.create(holding("db", "srv_1", 1)).await.unwrap();
    services.delete(&ours(), &name("db"), Deletes::Any).await.unwrap().unwrap();
    let (ours, db, on) = (ours(), id("svc_db"), server("srv_1"));
    let late = || services.change(&ours, &db, &on, started());
    assert_eq!(late().await, Ok(None));
    assert_eq!(services.of_team(&ours).await.unwrap(), []);

    let next = MarketplaceService { id: id("svc_next"), ..holding("db", "srv_1", 1) };
    services.create(next.clone()).await.unwrap();
    assert_eq!(late().await, Ok(None));
    assert_eq!(services.removed(&ours, &on, &db).await, Ok(true));
    assert_eq!(services.find(&ours, &name("db")).await.unwrap(), Some(next));
}

/// Its server may have asked what it is to run a moment before, whatever it said of the service since.
pub async fn a_service_is_remembered_whatever_its_status_unless_it_has_no_server(
    (services, servers): &(impl GoneServices, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    let failed = ServiceChange::Failed("no such image".to_owned());
    for (named, said) in [("asked", None), ("failed", Some(failed)), ("running", Some(started()))] {
        let service = holding(named, "srv_1", 1);
        services.create(service.clone()).await.unwrap();
        if let Some(said) = said {
            services.change(&ours(), &service.id, &server("srv_1"), said).await.unwrap().unwrap();
        }
        services.delete(&ours(), &service.name, Deletes::Any).await.unwrap().unwrap();
    }
    let nowhere = MarketplaceService { server: None, ..holding("nowhere", "srv_1", 1) };
    services.create(nowhere).await.unwrap();
    services.delete(&ours(), &name("nowhere"), Deletes::Any).await.unwrap().unwrap();
    assert_eq!(left_on_srv_1(services).await, ["svc_asked", "svc_failed", "svc_running"].map(id));
}

/// `NoneOnARetiredServer`: one that is retired may never answer again.
pub async fn a_retired_server_has_nothing_left_to_remove(
    (services, servers): &(impl GoneServices, impl ServerStore),
) {
    for (on, named) in [("srv_1", "db"), ("srv_2", "cache")] {
        calls(servers, on, &ours(), None, true).await;
        services.create(holding(named, on, 1)).await.unwrap();
        services.delete(&ours(), &name(named), Deletes::Any).await.unwrap().unwrap();
    }
    assert!(servers.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert_eq!(left_on_srv_1(services).await, [id("svc_db")], "a draining one removes it yet");
    assert!(servers.retire(&server("srv_1")).await.unwrap());
    assert_eq!(left_on_srv_1(services).await, []);
    assert_eq!(services.to_remove(&ours(), &server("srv_2")).await, Ok(vec![id("svc_cache")]));

    // A last word of the retired one, on a service that had no server yet.
    let late = MarketplaceService { server: None, memory_mb: None, ..holding("late", "srv_1", 1) };
    services.create(late.clone()).await.unwrap();
    services.change(&ours(), &late.id, &server("srv_1"), started()).await.unwrap().unwrap();
    services.delete(&ours(), &late.name, Deletes::Any).await.unwrap().unwrap();
    assert_eq!(left_on_srv_1(services).await, []);
}

/// `weft_testkit::marketplace_gone_contract!(((services, servers), guard))`, the two over one database.
#[macro_export]
macro_rules! marketplace_gone_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_gone_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_store; async $make, $run;
                a_deleted_service_is_remembered_until_its_own_server_says_that_it_is_gone,
                another_servers_word_on_a_deleted_service_changes_nothing,
                a_word_on_a_deleted_service_writes_nothing,
                a_service_is_remembered_whatever_its_status_unless_it_has_no_server,
                a_retired_server_has_nothing_left_to_remove);
        }
    };
    ($make:expr) => {
        mod marketplace_gone_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_store; sync $make;
                a_deleted_service_is_remembered_until_its_own_server_says_that_it_is_gone,
                another_servers_word_on_a_deleted_service_changes_nothing,
                a_word_on_a_deleted_service_writes_nothing,
                a_service_is_remembered_whatever_its_status_unless_it_has_no_server,
                a_retired_server_has_nothing_left_to_remove);
        }
    };
}

#[macro_export]
macro_rules! marketplace_store_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_store; async $make, $run;
                keeps_each_teams_services_apart_by_name,
                refuses_a_name_the_team_has_and_a_service_past_its_limit,
                keeps_a_services_id_and_bucket_to_its_team,
                changes_a_service_as_it_is_held, deletes_only_the_teams_own_service,
                another_teams_backup_config_does_not_take_over_the_services);
        }
    };
    ($make:expr) => {
        mod marketplace_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_store; sync $make;
                keeps_each_teams_services_apart_by_name,
                refuses_a_name_the_team_has_and_a_service_past_its_limit,
                keeps_a_services_id_and_bucket_to_its_team,
                changes_a_service_as_it_is_held, deletes_only_the_teams_own_service,
                another_teams_backup_config_does_not_take_over_the_services);
        }
    };
}
