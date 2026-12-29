//! The `MarketplaceStore` contract: `weft_testkit::marketplace_store_contract!((store, guard))`.

use weft_domain::marketplace::{
    MAX_SERVICES, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, ServiceChange, ServiceStatus,
    TemplateId,
};
use weft_domain::{BucketPlace, CronSchedule, ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, MarketplaceStoreError};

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
    ServiceChange::Started { server: ServerId::parse("srv_1").unwrap(), port: 5432 }
}

pub async fn changes_a_service_as_it_is_held(store: &impl MarketplaceStore) {
    let (ours, theirs, db) = (team("team_a"), team("team_b"), name("shop-db"));
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    let running = store.change(&ours, &db, started()).await.unwrap().unwrap();
    assert_eq!((running.status, running.port), (ServiceStatus::Running, Some(5432)));
    assert_eq!(store.change(&theirs, &db, ServiceChange::Stopped).await, Ok(None));
    let again = store.change(&ours, &db, started()).await;
    assert_eq!(again, Err(MarketplaceStoreError::NotNow(ServiceStatus::Running)), "it runs already");
    assert_eq!(store.find(&ours, &db).await.unwrap(), Some(running));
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
        access_key: "AKIAEXAMPLE".to_owned(),
        sealed_secret: vec![1, 2, 3],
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
    assert_eq!(store.backup_configured_ids(&ours).await, Ok([id.clone()].into()));

    no_backup_config_for(store, &theirs, &id).await;
    assert_eq!(store.clear_backup_config(&ours, &id).await, Ok(true));
    assert_eq!(store.backup_config(&ours, &id).await, Ok(None));
}

/// What a team is told of the bucket of a service that is not its own: that there is none, to read or to take away.
async fn no_backup_config_for(store: &impl MarketplaceStore, theirs: &TeamId, id: &ServiceId) {
    assert_eq!(store.backup_config(theirs, id).await, Ok(None));
    assert_eq!(store.backup_configured_ids(theirs).await, Ok(Default::default()));
    assert_eq!(store.clear_backup_config(theirs, id).await, Ok(false));
}

pub async fn deletes_only_the_teams_own_service(store: &impl MarketplaceStore) {
    store.create(service("team_a", "shop-db", "svc_a1")).await.unwrap();
    store.create(service("team_b", "shop-db", "svc_b1")).await.unwrap();
    assert_eq!(store.delete(&team("team_a"), &name("shop-db")).await.unwrap(), Some(Default::default()));
    assert_eq!(store.delete(&team("team_a"), &name("shop-db")).await.unwrap(), None);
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
        access_key: "AKIA".to_owned(),
        sealed_secret: vec![1, 2, 3],
        schedule: None,
        connected_at: Timestamp::from_millis(1),
    };
    store.set_backup_config(config("team_a", "ours")).await.unwrap();
    store.set_backup_config(config("team_b", "theirs")).await.unwrap();
    let service = ServiceId::parse("svc_a1").unwrap();
    assert_eq!(store.backup_config(&team("team_a"), &service).await.unwrap(), Some(config("team_a", "ours")));
    assert!(store.backup_configured_ids(&team("team_b")).await.unwrap().is_empty());
    store.set_backup_config(config("team_a", "moved")).await.unwrap();
    assert_eq!(
        store.backup_config(&team("team_a"), &service).await.unwrap(),
        Some(config("team_a", "moved"))
    );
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
