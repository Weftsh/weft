//! The kinds of sealed value, each written, read and removed through the store port that keeps it, for the
//! `SealedValues` contract (`crate::sealed_values`).

use weft_domain::marketplace::{
    MarketplaceBackupConfig, MarketplaceName, MarketplaceService, ServiceStatus, TemplateId,
};
use weft_domain::{
    BucketPlace, CloudAccount, CloudKind, ConnectionKey, EnvName, EnvTarget, MonthlyPrice, ProjectId,
    ScalingMode, ServerConnection, ServerId, ServiceId, SshTarget, StorageConnection, TeamId, Timestamp,
    WebhookEndpoint, WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{
    CloudStore, EnvStore, IdempotencyStore, MarketplaceStore, SealedKind, SealedValues, ServerStore,
    StorageStore, StoredEnv, Taken, WebhookStore,
};

/// One kind of sealed value, `n` naming one value of it, written and read as its own store does.
#[allow(async_fn_in_trait)]
pub trait Kind {
    type Store: SealedValues;
    const KIND: SealedKind;
    /// The kinds a value of this one is always kept with.
    const BESIDE: &'static [SealedKind] = &[];

    /// The store can change non-secret columns on a row that also holds sealed bytes (PR #83).
    const HAS_METADATA_UPDATE: bool = false;

    fn store(&self) -> &Self::Store;

    async fn put(&self, n: u8, sealed: &[u8]);

    /// The value's sealed bytes, and everything else its store keeps beside them, as text.
    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)>;

    async fn remove(&self, n: u8);

    /// Change non-secret columns for value `n`, leaving sealed bytes alone. Kinds with
    /// [`Self::HAS_METADATA_UPDATE`] must implement this; a buggy store that wrote sealed from a stale
    /// read fails the contract.
    async fn update_metadata(&self, _n: u8) {
        assert!(!Self::HAS_METADATA_UPDATE, "{} must implement update_metadata", Self::KIND.as_str());
    }
}

fn team(n: u8) -> TeamId {
    TeamId::parse(&format!("team_{n}")).unwrap()
}

/// A project's variables.
#[derive(Debug)]
pub struct Variables<'a, S>(pub &'a S);

impl<S: EnvStore + SealedValues> Kind for Variables<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::Variables;

    fn store(&self) -> &S {
        self.0
    }

    async fn put(&self, n: u8, sealed: &[u8]) {
        let name = EnvName::parse(&format!("KEY_{n}")).unwrap();
        let value = StoredEnv {
            name,
            target: EnvTarget::Preview,
            sealed: sealed.to_vec(),
            write_only: false,
            service: None,
            updated_at: Timestamp::from_millis(7),
        };
        self.0.set(&ProjectId::parse("prj_shop").unwrap(), value).await.unwrap();
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let values = self.0.list(&ProjectId::parse("prj_shop").unwrap()).await.unwrap();
        let value = values.into_iter().find(|v| v.name.as_str() == format!("KEY_{n}"))?;
        Some((value.sealed, format!("{:?} {:?}", value.target, value.updated_at)))
    }

    async fn remove(&self, n: u8) {
        let name = EnvName::parse(&format!("KEY_{n}")).unwrap();
        self.0.unset(&ProjectId::parse("prj_shop").unwrap(), &name).await.unwrap();
    }
}

/// The keys Weft made to reach servers over SSH.
#[derive(Debug)]
pub struct SshKeys<'a, S>(pub &'a S);

fn server(n: u8) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

impl<S: ServerStore + SealedValues> Kind for SshKeys<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::SshKeys;

    fn store(&self) -> &S {
        self.0
    }

    /// A person's change to a key is a swap, as rotating it is.
    async fn put(&self, n: u8, sealed: &[u8]) {
        let key = ConnectionKey {
            public_key: format!("ssh-ed25519 AAAA{n} weft@srv_{n}"),
            sealed_key: sealed.to_vec(),
        };
        match self.0.connection(&team(1), &server(n)).await.unwrap() {
            Some(held) => {
                let from = held.key.map(|held| held.public_key);
                assert!(self.0.swap_key(&team(1), &server(n), from.as_deref(), Some(key)).await.unwrap());
            }
            None => {
                let connection = ServerConnection {
                    id: server(n),
                    team: team(1),
                    target: SshTarget::parse("203.0.113.9", Some("deploy"), Some("2222")).unwrap(),
                    key: Some(key),
                    host_key: None,
                    created_at: Timestamp::from_millis(7),
                };
                self.0.connect(connection).await.unwrap();
            }
        }
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let held = self.0.connection(&team(1), &server(n)).await.unwrap()?;
        let key = held.key?;
        Some((key.sealed_key, format!("{} {:?} {:?}", key.public_key, held.target, held.created_at)))
    }

    async fn remove(&self, n: u8) {
        self.0.disconnect(&team(1), &server(n)).await.unwrap();
    }
}

/// Teams' cloud tokens.
#[derive(Debug)]
pub struct CloudTokens<'a, S>(pub &'a S);

impl<S: CloudStore + SealedValues> Kind for CloudTokens<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::CloudTokens;
    const HAS_METADATA_UPDATE: bool = true;

    fn store(&self) -> &S {
        self.0
    }

    async fn put(&self, n: u8, sealed: &[u8]) {
        let account = CloudAccount {
            team: team(n),
            kind: CloudKind::Hetzner,
            region: "fsn1".to_owned(),
            max_servers: 3,
            scaling: ScalingMode::On,
            sealed_token: sealed.to_vec(),
            created_at: Timestamp::from_millis(5),
            price: MonthlyPrice::from_decimal("4.51", "EUR"),
            size: None,
        };
        self.0.connect(account).await.unwrap();
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let accounts = self.0.accounts(&team(n)).await.unwrap();
        let account = accounts.into_iter().find(|a| a.kind == CloudKind::Hetzner)?;
        let rest = format!(
            "{} {} {:?} {:?} {:?}",
            account.region, account.max_servers, account.scaling, account.created_at, account.price
        );
        Some((account.sealed_token, rest))
    }

    async fn remove(&self, n: u8) {
        self.0.disconnect(&team(n), CloudKind::Hetzner).await.unwrap();
    }

    async fn update_metadata(&self, n: u8) {
        assert!(self.0.set_scaling(&team(n), CloudKind::Hetzner, ScalingMode::Off).await.unwrap());
    }
}

/// Teams' buckets' secrets.
#[derive(Debug)]
pub struct BucketSecrets<'a, S>(pub &'a S);

impl<S: StorageStore + SealedValues> Kind for BucketSecrets<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::BucketSecrets;

    fn store(&self) -> &S {
        self.0
    }

    async fn put(&self, n: u8, sealed: &[u8]) {
        let place =
            BucketPlace::parse("https://s3.eu-central-1.amazonaws.com", "eu-central-1", "shop", Some("weft"))
                .unwrap();
        let connection = StorageConnection {
            team: team(n),
            place,
            access_key: format!("AKIA{n}"),
            sealed_secret: sealed.to_vec(),
            connected_at: Timestamp::from_millis(1_000),
        };
        self.0.connect(connection).await.unwrap();
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let held = self.0.connection(&team(n)).await.unwrap()?;
        Some((held.sealed_secret, format!("{:?} {} {:?}", held.place, held.access_key, held.connected_at)))
    }

    async fn remove(&self, n: u8) {
        self.0.disconnect(&team(n)).await.unwrap();
    }
}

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

    fn store(&self) -> &S {
        self.0
    }

    /// A service's password is written once, as it is made: another is a service made again.
    async fn put(&self, n: u8, sealed: &[u8]) {
        self.0.delete(&team(1), &service_name(n)).await.unwrap();
        keep_service(self.0, n, sealed).await;
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let mut held = self.0.find(&team(1), &service_name(n)).await.unwrap()?;
        let sealed = std::mem::take(&mut held.sealed_password);
        Some((sealed, format!("{held:?}")))
    }

    async fn remove(&self, n: u8) {
        self.0.delete(&team(1), &service_name(n)).await.unwrap();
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

    async fn put(&self, n: u8, sealed: &[u8]) {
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
            access_key: format!("AKIA{n}"),
            sealed_secret: sealed.to_vec(),
            schedule: None,
            connected_at: Timestamp::from_millis(1_000),
        };
        self.0.set_backup_config(config).await.unwrap();
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let mut held = self.0.backup_config(&team(1), &service(n)).await.unwrap()?;
        let sealed = std::mem::take(&mut held.sealed_secret);
        Some((sealed, format!("{held:?} {}", held.access_key)))
    }

    async fn remove(&self, n: u8) {
        self.0.clear_backup_config(&team(1), &service(n)).await.unwrap();
    }
}

/// The answers kept under idempotency keys.
#[derive(Debug)]
pub struct Answers<'a, S>(pub &'a S);

impl<S: IdempotencyStore + SealedValues> Kind for Answers<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::Answers;

    fn store(&self) -> &S {
        self.0
    }

    async fn put(&self, n: u8, sealed: &[u8]) {
        let key = format!("key-{n}");
        // Each key taken at a time of its own, and nothing taken counts as run out: a store may clear every run-out
        // key in a scope as it takes one.
        let (now, none_ran_out) = (taken_at(n), Timestamp::from_millis(0));
        self.0.take("team_1", &key, "fingerprint", now, none_ran_out).await.unwrap();
        self.0.answer("team_1", &key, 201, sealed.to_vec()).await.unwrap();
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let (now, kept) = (Timestamp::from_millis(60), Timestamp::from_millis(0));
        match self.0.take("team_1", &format!("key-{n}"), "fingerprint", now, kept).await.unwrap() {
            Taken::Answered { fingerprint, status, sealed_body } => {
                Some((sealed_body, format!("{fingerprint} {status}")))
            }
            Taken::InFlight | Taken::Fresh => None,
        }
    }

    /// An answer goes when its key is taken again after it ran out, and with it only keys taken before it.
    async fn remove(&self, n: u8) {
        let (now, ran_out) =
            (Timestamp::from_millis(1_000), Timestamp::from_millis(taken_at(n).as_millis() + 1));
        self.0.take("team_1", &format!("key-{n}"), "fingerprint", now, ran_out).await.unwrap();
    }
}

fn taken_at(n: u8) -> Timestamp {
    Timestamp::from_millis(50 + u64::from(n))
}

/// A webhook endpoint's signing secret (decision 0209).
#[derive(Debug)]
pub struct WebhookSecrets<'a, S>(pub &'a S);

impl<S: WebhookStore + SealedValues> Kind for WebhookSecrets<'_, S> {
    type Store = S;
    const KIND: SealedKind = SealedKind::WebhookSecrets;
    const HAS_METADATA_UPDATE: bool = true;

    fn store(&self) -> &S {
        self.0
    }

    async fn put(&self, n: u8, sealed: &[u8]) {
        let id = WebhookEndpointId::parse(&format!("whook_{n}")).unwrap();
        let team = team(n);
        if self.0.get(&team, &id).await.unwrap().is_some() {
            assert!(self.0.set_secret(&team, &id, sealed, Timestamp::from_millis(9)).await.unwrap());
            return;
        }
        self.0
            .create(&WebhookEndpoint {
                id,
                team,
                url: WebhookUrl::parse("https://hooks.example.com/weft").unwrap(),
                events: vec![WebhookEventType::DeploySucceeded],
                enabled: true,
                sealed_secret: sealed.to_vec(),
                created_at: Timestamp::from_millis(7),
                updated_at: Timestamp::from_millis(7),
            })
            .await
            .unwrap();
    }

    async fn read(&self, n: u8) -> Option<(Vec<u8>, String)> {
        let id = WebhookEndpointId::parse(&format!("whook_{n}")).unwrap();
        let endpoint = self.0.get(&team(n), &id).await.unwrap()?;
        Some((
            endpoint.sealed_secret,
            format!("{} {} {:?}", endpoint.url.to_url(), endpoint.enabled, endpoint.updated_at),
        ))
    }

    async fn remove(&self, n: u8) {
        let id = WebhookEndpointId::parse(&format!("whook_{n}")).unwrap();
        self.0.delete(&team(n), &id).await.unwrap();
    }

    async fn update_metadata(&self, n: u8) {
        let id = WebhookEndpointId::parse(&format!("whook_{n}")).unwrap();
        let mut endpoint = self.0.get(&team(n), &id).await.unwrap().expect("endpoint for metadata update");
        // Stale sealed bytes a buggy UPDATE would write back over a concurrent reseal / set_secret.
        endpoint.sealed_secret = b"stale-overwrite".to_vec();
        endpoint.created_at = Timestamp::from_millis(99);
        endpoint.url = WebhookUrl::parse("https://hooks.example.com/metadata").unwrap();
        endpoint.enabled = !endpoint.enabled;
        endpoint.updated_at = Timestamp::from_millis(42);
        assert!(self.0.update(&endpoint).await.unwrap());
    }
}
