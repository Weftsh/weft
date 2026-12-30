//! The kinds of sealed value kept with marketplace services, for the `SealedValues` contract (`crate::sealed_kinds`).

use weft_domain::marketplace::{
    BackupKey, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, ServiceChange, ServiceStatus,
    TemplateId,
};
use weft_domain::{BucketPlace, ServerId, ServiceId, Timestamp};
use weft_ports::{Deletes, MarketplaceStore, SealedKind, SealedValues};

use crate::sealed_kinds::{Kind, team};

/// The passwords of teams' marketplace services.
#[derive(Debug)]
pub struct ServicePasswords<'a, S>(pub &'a S);

fn service(n: u8) -> ServiceId {
    ServiceId::parse(&format!("svc_{n}")).unwrap()
}

fn service_name(n: u8) -> MarketplaceName {
    MarketplaceName::parse(&format!("db-{n}")).unwrap()
}

/// Service `n`, kept, its password `sealed`.
async fn keep_service<S: MarketplaceStore>(store: &S, n: u8, sealed: &[u8]) {
    let kept = MarketplaceService {
        id: service(n),
        team: team(1),
        name: service_name(n),
        template: TemplateId::parse("neon").unwrap(),
        status: ServiceStatus::Running,
        server: None,
        image: None,
        memory_mb: None,
        port: Some(5432),
        work: None,
        sealed_password: sealed.to_vec(),
        links: Default::default(),
        created_at: Timestamp::from_millis(7),
        detail: None,
    };
    store.create(kept).await.unwrap();
}

impl<S: MarketplaceStore + SealedValues> Kind for ServicePasswords<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::ServicePasswords;
    const HAS_METADATA_UPDATE: bool = true;

    fn store(&self) -> &S {
        self.0
    }

    /// A service's password is written once, as it is made: another is a service made again.
    async fn put(&self, n: u8, sealed: &[u8]) {
        self.0.delete(&team(1), &service_name(n), Deletes::Any).await.unwrap();
        keep_service(self.0, n, sealed).await;
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let mut held = self.0.find(&team(1), &service_name(n)).await.unwrap()?;
        let sealed = std::mem::take(&mut held.sealed_password);
        Some((sealed, format!("{held:?}")))
    }

    async fn remove(&self, n: u8) {
        self.0.delete(&team(1), &service_name(n), Deletes::Any).await.unwrap();
    }

    async fn update_metadata(&self, n: u8) {
        let (said_by, why) = (ServerId::parse("srv_1").unwrap(), ServiceChange::Stopped("it ended".into()));
        let stopped = self.0.change(&team(1), &service(n), &said_by, why).await.unwrap();
        assert_eq!(stopped.map(|service| service.status), Some(ServiceStatus::Stopped));
    }
}

/// The secrets of the buckets marketplace services are backed up to.
#[derive(Debug)]
pub struct BackupSecrets<'a, S>(pub &'a S);

impl<S: MarketplaceStore + SealedValues> Kind for BackupSecrets<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::BackupSecrets;
    const BESIDE: &'static [SealedKind] = &[SealedKind::ServicePasswords];

    fn store(&self) -> &S {
        self.0
    }

    /// Every other service goes by its team's key: what is sealed with it is a value like the rest.
    async fn put(&self, n: u8, sealed: &[u8]) {
        let sealed = sealed.to_vec();
        self.point(
            n,
            match n % 2 {
                0 => BackupKey::Teams { sealed_nothing: sealed },
                _ => BackupKey::Own { access_key: format!("AKIA{n}"), sealed_secret: sealed },
            },
        )
        .await;
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let held = self.0.backup_config(&team(1), &service(n)).await.unwrap()?;
        let shown = format!("{held:?}");
        Some(match held.key {
            BackupKey::Own { access_key, sealed_secret } => (sealed_secret, format!("{shown} {access_key}")),
            BackupKey::Teams { sealed_nothing } => (sealed_nothing, shown),
        })
    }

    async fn remove(&self, n: u8) {
        self.0.clear_backup_config(&team(1), &service(n)).await.unwrap();
    }
}

impl<S: MarketplaceStore> BackupSecrets<'_, S> {
    /// Has service `n`, made if it is not there, backed up to a bucket that `key` opens.
    async fn point(&self, n: u8, key: BackupKey) {
        if self.0.find(&team(1), &service_name(n)).await.unwrap().is_none() {
            keep_service(self.0, n, b"password").await;
        }
        let place =
            BucketPlace::parse("https://s3.eu-central-1.amazonaws.com", "eu-central-1", "shop", Some("db"))
                .unwrap();
        let config = MarketplaceBackupConfig {
            service: service(n),
            team: team(1),
            place,
            key,
            schedule: None,
            connected_at: Timestamp::from_millis(1_000),
        };
        self.0.set_backup_config(config).await.unwrap();
    }
}
