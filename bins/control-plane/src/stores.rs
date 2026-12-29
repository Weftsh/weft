//! Which store implements each port: Postgres when the control plane is given one, memory otherwise.

use weft_adapter_fakes::{
    MemoryAccounts, MemoryBypass, MemoryClouds, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs,
    MemoryLogs, MemoryProjects, MemoryServers,
};
use weft_adapter_postgres::PgStores;
use weft_application::Autoscaling;
use weft_ports::AppKeyStore;
use weft_ports::{
    ActivityStore, AlertStore, AllowanceStore, AppStateStore, BackgroundJobStore, BucketPasses, BypassStore,
    ChallengeStore, Clock, DeletedBranches, DeploymentStore, DiskWriteStore, EdgeStore, EnvStore,
    GoneServices, HygieneStore, IdempotencyStore, Ids, InstallKeyStore, InvitationStore, JobQueue,
    KeyedRevisions, KeyedServers, LogStore, MetricStore, MoveStore, NetworkStore, ProjectStore,
    PublishedNameStore, ReferralStore, ScheduledBackups, SealedValues, Sealer, ServerStore, ShareLinkStore,
    SpreadStore, SshInstallStore, StorageStore, StripeEventStore, TellsOfBilling, TellsOfClouds,
    TellsOfDomains, TellsOfEdges, TellsOfMoves, TellsOfRollout, TellsOfServers, TellsOfSpreads,
    TellsOfTakedowns, TellsOfUptime, UploadStore, WebhookStore,
};

pub trait Stores:
    Send
    + Sync
    + Sized
    + 'static
    + crate::delivery_reads::ReadDeliveries
    + crate::job_details_reads::ReadJobDetails
    + crate::marketplace_reads::ReadMarketplace
    + crate::project_deletion::DeleteProject
    + crate::project_deployments_reads::ReadProjectDeployments
    + crate::project_key_reads::ReadProjectKey
    + crate::project_list_reads::ReadProjectList
    + crate::project_metrics_reads::ReadProjectMetrics
    + crate::project_stops::StopProject
    + crate::routing_reads::ReadRouting
    + crate::server_list_reads::ReadServerList
{
    type Projects: ProjectStore + 'static;
    type Deployments: DeploymentStore + DeletedBranches + BucketPasses + KeyedRevisions + 'static;
    type Jobs: JobQueue + 'static;
    type Servers: ServerStore
        + MoveStore
        + SpreadStore
        + EdgeStore
        + ChallengeStore
        + PublishedNameStore
        + SealedValues
        + KeyedServers
        + InstallKeyStore
        + SshInstallStore
        + TellsOfEdges<Self::Activity>
        + TellsOfMoves<Self::Activity>
        + TellsOfServers<Self::Activity>
        + TellsOfSpreads<Self::Activity>
        + 'static;
    type Env: EnvStore + SealedValues + 'static;
    type Logs: LogStore + 'static;
    type Domains: TellsOfDomains<Self::Activity> + 'static;
    type Bypass: BypassStore + 'static;
    type Accounts: InvitationStore + 'static;
    type Clouds: TellsOfClouds<Self::Activity> + SealedValues + 'static;
    type Activity: ActivityStore + AlertStore + 'static;
    type Idempotency: IdempotencyStore + SealedValues + 'static;
    /// Each team's own bucket (decision 0046).
    type Storage: StorageStore + SealedValues + 'static;
    /// What each app did by the minute (decision 0054).
    type Metrics: MetricStore + 'static;
    /// Each production's uptime checks, standing and outages (decision 0055).
    type Uptime: TellsOfUptime<Self::Activity> + 'static;
    /// Each project's background jobs and their deliveries (decision 0057).
    type BackgroundJobs: BackgroundJobStore + 'static;
    /// The agent rollout every control plane on the store shares (decision 0069).
    type Rollouts: TellsOfRollout<Self::Activity> + 'static;
    /// What each server's apps wrote to its disk (decision 0082).
    type DiskWrites: DiskWriteStore + 'static;
    /// Each team's hosted plan with its billing lock, and Stripe's events until they are handled (decision 0087).
    type Billing: TellsOfBilling<Self::Activity> + StripeEventStore + 'static;
    /// Each team's daily allowance of projects and servers (decision 0088).
    type Allowances: AllowanceStore + 'static;
    /// Reports of abuse and the projects taken down (decision 0089).
    type Abuse: TellsOfTakedowns<Self::Activity> + 'static;
    /// Folders uploaded to deploy (decision 0096).
    type Uploads: UploadStore + 'static;
    /// What each server last said of the apps it serves (decision 0097).
    type AppStates: AppStateStore + 'static;
    /// Each team's private networks (decision 0167).
    type Networks: NetworkStore + 'static;
    /// Marketplace services and BYO-S3 backups (decision 0214).
    type Marketplace: GoneServices + ScheduledBackups + SealedValues + 'static;
    /// A record of each share link made, and who revoked one (decision 0186).
    type ShareLinks: ShareLinkStore + 'static;
    /// How many times each project's production key was rotated, and what each revision was given (decision 0187).
    type AppKeys: AppKeyStore + 'static;
    /// Personal referral codes and attributed signups (decision 0197).
    type Referrals: ReferralStore + 'static;
    /// Server Hygiene & Patch Status reports (decision 0212).
    type Hygiene: HygieneStore + 'static;
    /// Outbound Standard Webhooks (decision 0209).
    type Webhooks: WebhookStore + SealedValues + 'static;
}

/// Everything in memory: tests, and a control plane started without a database (lost when it stops).
#[derive(Debug)]
pub struct InMemory;

impl Stores for InMemory {
    type Projects = MemoryProjects;
    type Deployments = MemoryDeployments;
    type Jobs = MemoryJobs;
    type Servers = MemoryServers;
    type Env = MemoryEnv;
    type Logs = MemoryLogs;
    type Domains = MemoryDomains;
    type Bypass = MemoryBypass;
    type Accounts = MemoryAccounts;
    type Clouds = MemoryClouds;
    type Activity = weft_adapter_fakes::MemoryActivity;
    type Idempotency = weft_adapter_fakes::MemoryIdempotency;
    type Storage = weft_adapter_fakes::MemoryStorage;
    type Metrics = weft_adapter_fakes::MemoryMetrics;
    type Uptime = weft_adapter_fakes::MemoryUptime;
    type BackgroundJobs = weft_adapter_fakes::MemoryBackgroundJobs;
    type Rollouts = weft_adapter_fakes::MemoryRollouts;
    type DiskWrites = weft_adapter_fakes::MemoryDiskWrites;
    type Billing = weft_adapter_fakes::MemoryBilling;
    type Allowances = weft_adapter_fakes::MemoryAllowances;
    type Abuse = weft_adapter_fakes::MemoryAbuse;
    type Uploads = weft_adapter_fakes::MemoryUploads;
    type AppStates = weft_adapter_fakes::MemoryAppStates;
    type Networks = weft_adapter_fakes::MemoryNetworks;
    type Marketplace = weft_adapter_fakes::MemoryMarketplace;
    type ShareLinks = weft_adapter_fakes::MemoryShareLinks;
    type AppKeys = weft_adapter_fakes::MemoryAppKeys;
    type Referrals = weft_adapter_fakes::MemoryReferrals;
    type Hygiene = weft_adapter_fakes::MemoryHygiene;
    type Webhooks = weft_adapter_fakes::MemoryWebhooks;
}

/// Everything in Postgres, over one connection pool: what survives a restart, and what several control-plane
/// instances can share.
#[derive(Debug)]
pub struct Postgres;

impl Stores for Postgres {
    type Projects = PgStores;
    type Deployments = PgStores;
    type Jobs = PgStores;
    type Servers = PgStores;
    type Env = PgStores;
    type Logs = PgStores;
    type Domains = PgStores;
    type Bypass = PgStores;
    type Accounts = PgStores;
    type Clouds = PgStores;
    type Activity = PgStores;
    type Idempotency = PgStores;
    type Storage = PgStores;
    type Metrics = PgStores;
    type Uptime = PgStores;
    type BackgroundJobs = PgStores;
    type Rollouts = PgStores;
    type DiskWrites = PgStores;
    type Billing = PgStores;
    type Allowances = PgStores;
    type Abuse = PgStores;
    type Uploads = PgStores;
    type AppStates = PgStores;
    type Networks = PgStores;
    type Marketplace = PgStores;
    type ShareLinks = PgStores;
    type AppKeys = PgStores;
    type Referrals = PgStores;
    type Hygiene = PgStores;
    type Webhooks = PgStores;
}

/// The autoscaler over this control plane's stores.
pub type AutoscalingOf<'a, S> = Autoscaling<
    'a,
    <S as Stores>::Servers,
    <S as Stores>::Clouds,
    <S as Stores>::Jobs,
    <S as Stores>::Activity,
    <S as Stores>::Projects,
    <S as Stores>::Domains,
    <S as Stores>::Metrics,
    <S as Stores>::Deployments,
    dyn Sealer,
    dyn Ids,
    dyn Clock,
>;

/// Apps moving between a team's servers, over this control plane's stores.
pub type MovingOf<'a, S> = weft_application::Moving<
    'a,
    <S as Stores>::Servers,
    <S as Stores>::Projects,
    <S as Stores>::Activity,
    <S as Stores>::Domains,
    dyn Ids,
    dyn Clock,
>;

/// Reports of abuse and takedowns (decision 0089), over this control plane's stores.
pub type AbuseOf<'a, S> = weft_application::Abuse<
    'a,
    <S as Stores>::Abuse,
    <S as Stores>::Projects,
    <S as Stores>::Domains,
    <S as Stores>::Activity,
    dyn Clock,
    dyn Ids,
>;

/// One of each store, as `AppState::new` takes them.
pub type StoreSet<S> = (
    <S as Stores>::Projects,
    <S as Stores>::Deployments,
    <S as Stores>::Jobs,
    <S as Stores>::Servers,
    <S as Stores>::Env,
    <S as Stores>::Logs,
    <S as Stores>::Domains,
    <S as Stores>::Bypass,
    <S as Stores>::Accounts,
    <S as Stores>::Clouds,
    <S as Stores>::Activity,
    <S as Stores>::Idempotency,
    <S as Stores>::Storage,
    <S as Stores>::Metrics,
    <S as Stores>::Uptime,
    <S as Stores>::BackgroundJobs,
    <S as Stores>::Rollouts,
    <S as Stores>::DiskWrites,
    <S as Stores>::Billing,
    <S as Stores>::Allowances,
    <S as Stores>::Abuse,
    <S as Stores>::Uploads,
    <S as Stores>::AppStates,
    <S as Stores>::Networks,
    <S as Stores>::Marketplace,
    <S as Stores>::ShareLinks,
    <S as Stores>::AppKeys,
    <S as Stores>::Referrals,
    <S as Stores>::Hygiene,
    <S as Stores>::Webhooks,
);

impl Postgres {
    /// One pool serves every store.
    #[must_use]
    pub fn every_store(s: &PgStores) -> StoreSet<Self> {
        (
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
            s.clone(),
        )
    }
}
