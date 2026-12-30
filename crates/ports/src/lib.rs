//! Ports: what the application needs from the world, as traits.
//!
//! Each port has an in-memory fake in `weft-adapter-fakes` and a contract suite in `weft-testkit` that the
//! fake and every real adapter pass unchanged. Async methods return `impl Future + Send` so adapters can be
//! driven from any executor and the application never names one.

pub mod abuse;
pub mod accounts;
pub mod activity;
pub mod alerts;
pub mod allowances;
pub mod analytics;
pub mod app_keys;
pub mod app_states;
pub mod authorized_keys;
pub mod background_jobs;
pub mod billing;
pub mod billing_events;
pub mod blobs;
pub mod bounded;
pub mod bucket_passes;
pub mod build_cache;
pub mod bypass;
pub mod certificates;
pub mod challenge_store;
pub mod changes;
pub mod clock;
pub mod clouds;
pub mod commands;
pub mod compute;
pub mod config;
pub mod control_plane_log;
pub mod deleted_branches;
pub mod deployments;
pub mod disk_writes;
pub mod dns;
pub mod domain_check;
pub mod domains;
pub mod edges;
pub mod env;
pub mod figures;
pub mod github;
pub mod github_app;
pub mod hygiene;
pub mod idempotency;
pub mod ids;
pub mod image_builds;
pub mod images;
pub mod import;
pub mod install_keys;
pub mod invitations;
pub mod jobs;
pub mod keyed;
pub mod logs;
pub mod mailer;
pub mod marketplace;
pub mod metrics;
pub mod moves;
pub mod networks;
pub mod object_store;
pub mod passwords;
pub mod projects;
pub mod published_names;
pub mod pull_requests;
pub mod referrals;
pub mod remote;
pub mod repo_changes;
pub mod repo_walk;
pub mod rollouts;
pub mod runtime;
pub mod runtime_services;
pub mod sealed;
pub mod secrets;
pub mod servers;
pub mod share_links;
pub mod signatures;
pub mod source;
pub mod spreads;
pub mod ssh_installs;
pub mod storage;
pub mod stripe_events;
pub mod tells;
pub mod tells_of_billing;
pub mod tells_of_clouds;
pub mod tells_of_domains;
pub mod tells_of_edges;
pub mod tells_of_moves;
pub mod tells_of_spreads;
pub mod toolchains;
pub mod uploads;
pub mod uptime;
pub mod webhooks;

pub use abuse::{AbuseStore, AbuseStoreError, ReputationError, UrlReputation};
pub use accounts::{AccountStore, AccountStoreError, Removal};
pub use activity::{ActivityStore, ActivityStoreError};
pub use alerts::{AddedAddress, AlertStore, AlertStoreError};
pub use allowances::{AllowanceStore, AllowanceStoreError, Took};
pub use analytics::{Analytics, AnalyticsError};
pub use app_keys::{AppKeyStore, AppKeyStoreError};
pub use app_states::{AppStateStore, AppStateStoreError};
pub use authorized_keys::{KEY_EDIT_COMMAND, KeyEdit};
pub use background_jobs::{BackgroundJobError, BackgroundJobStore};
pub use billing::{
    BalanceCredit, BillingError, BillingOfEach, BillingProvider, BillingStore, BillingStoreError,
    CheckoutSession, CheckoutState, CollectedInvoice, MOST_WAIT_FOR_BILLING, NewCheckout, Subscription,
};
pub use billing_events::{BillingEndpoint, BillingEvents, BillingEventsError, EVERY_EVENT};
pub use blobs::{BlobInfo, BlobStore, Listed, SignedFor, SignedUrl, signed_until};
pub use bounded::{
    AtMost, MOST_ANSWER, MOST_PAGES, MOST_REFUSAL, Unread, at_most, copy_at_most, read_at_most, text_at_most,
};
pub use bucket_passes::{BucketPasses, Uncleared};
pub use build_cache::{BuildCache, BuildCacheError};
pub use bypass::{BypassStore, BypassStoreError};
pub use certificates::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate, Publishing};
pub use challenge_store::{ChallengeStore, StoredChallenge};
pub use changes::{ChangeFeed, ChangeFeedError, Heard, Listening};
pub use clock::Clock;
pub use clouds::{CloudStore, CloudStoreError, Disconnected, LimitSet, Reserved};
pub use commands::{
    CommandError, CommandOutcome, CommandRunner, CommandServices, CommandSpec, dependency_programs,
};
pub use compute::{ComputeProvider, FloatingAddress, Machine, NewMachine, OfferedSize, ProviderError};
pub use config::{ConfigError, ConfigSource, FrameworkDetector, LARGEST_REPO_FILE, RepoFiles};
pub use control_plane_log::{ControlPlaneLog, ControlPlaneLogError};
pub use deleted_branches::DeletedBranches;
pub use deployments::{DeploymentStore, DeploymentStoreError, Named, Routed, Standing};
pub use disk_writes::{DiskWriteStore, DiskWriteStoreError};
pub use dns::{Allowance, Dns, DnsError, DnsListing};
pub use domain_check::{CertificateProbe, DomainResolver};
pub use domains::{DomainStore, DomainStoreError};
pub use edges::{EdgeOfEach, EdgeStore, EdgeWritten};
pub use env::{EnvStore, EnvStoreError, NamedEnv, StoredEnv};
pub use figures::{FigureStore, WordOfSpread};
pub use github::{GitHubError, GitHubSignIn, SentFor};
pub use github_app::{GitHubApp, InstallationStore, InstallationStoreError, InstalledRepo, Linked};
pub use hygiene::{HygieneStore, HygieneStoreError};
pub use idempotency::{IdempotencyStore, IdempotencyStoreError, Taken};
pub use ids::Ids;
pub use image_builds::{ImageBuild, ImageBuildError, ImageBuilder};
pub use images::{FetchError, ImageError, ImageFetcher, ImageOptimizer};
pub use import::{ImportError, ImportedProject, ImportedVariable, Importer};
pub use install_keys::{InstallAdmission, InstallKeyStore, OwnAdmission};
pub use invitations::InvitationStore;
pub use jobs::{JobQueue, JobQueueError, UNTOLD_AFTER};
pub use keyed::{InService, KeyedRevisions, KeyedServers, ServerOnKey};
pub use logs::{
    BUILD_PROCESS, KEPT_BUILD_LINES, KEPT_BUILDS, KEPT_LOG_LINES, LogLine, LogStore, LogStoreError,
    NewLogLine,
};
pub use mailer::{Mailer, MailerError};
pub use marketplace::{
    Deletes, Finished, GoneServices, MarketplaceStore, MarketplaceStoreError, NewLink, Relinked,
    ScheduledBackups,
};
pub use metrics::{
    KEPT_METRIC_MINUTES, MINUTE_MS, MetricRow, MetricStore, MetricStoreError, kept_metric_minutes,
};
pub use moves::MoveStore;
pub use networks::{NetworkStore, NetworkStoreError};
pub use object_store::{MOST_HELD, ObjectStore, StoreError, StoreOperation};
pub use passwords::{NoDigest, NotADigest, PasswordDigest, Passwords};
pub use projects::{FirewallChanged, ProjectStore, ProjectStoreError, Settings};
pub use published_names::{PublishedName, PublishedNameStore};
pub use pull_requests::{PullRequestError, PullRequests};
pub use referrals::{ReferralStore, ReferralStoreError};
pub use remote::{Credential, MOST_SAID, Ran, Remote, RemoteError, RemoteShell};
pub use repo_changes::{ChangedFiles, Changes, ChangesBase, RepoChanges, RepoChangesError};
pub use repo_walk::{Met, PastLimit, WalkLimits, walk_repo};
pub use rollouts::{RolloutStore, RolloutStoreError};
pub use runtime::{
    HeldTo, ImageProcess, MemoryStops, ProcessCalls, ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage,
};
pub use runtime_services::{ServiceFolder, ServicePort, ServiceProcess};
pub use sealed::{SealedAt, SealedKind, SealedStoreError, SealedValue, SealedValues};
pub use secrets::{KeyId, MessageAuth, OpenError, Sealer, SshKeyPair, SshKeys, Tokens};
pub use servers::{Heartbeat, KeySeen, ServerStore, ServerStoreError};
pub use share_links::{ShareLinkStore, ShareLinkStoreError};
pub use signatures::{SignatureCheck, Signer};
pub use source::{Fetched, Source, SourceError};
pub use spreads::SpreadStore;
pub use ssh_installs::{InstallBegun, SshInstallStore};
pub use storage::{Buckets, ConnectionOfEach, StorageStore, StorageStoreError};
pub use stripe_events::{StripeEvent, StripeEventStore, TakenEvent};
pub use tells::{
    EndOf, Mail, Recorded, TellsOfRollout, TellsOfServers, TellsOfTakedowns, TellsOfUptime, Word,
};
pub use tells_of_billing::TellsOfBilling;
pub use tells_of_clouds::TellsOfClouds;
pub use tells_of_domains::TellsOfDomains;
pub use tells_of_edges::TellsOfEdges;
pub use tells_of_moves::{FailedApp, OnlyWhile, TellsOfMoves};
pub use tells_of_spreads::TellsOfSpreads;
pub use toolchains::{Provided, ToolchainError, ToolchainPart, Toolchains};
pub use uploads::{UploadStore, UploadStoreError};
pub use uptime::{UptimeProbe, UptimeRecord, UptimeStore, UptimeStoreError};
pub use webhooks::{
    WebhookMessage, WebhookPostError, WebhookPoster, WebhookQueued, WebhookSigner, WebhookStore,
    WebhookStoreError,
};
