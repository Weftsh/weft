//! The one contract (PRD, "Agent-first surface"): every action has an API endpoint, a CLI command and an
//! MCP tool, all listed in `OPERATIONS`. Each surface has a parity test that fails if it lacks one, so a
//! UI-only or CLI-only feature cannot land.

pub mod abuse;
pub mod access;
pub mod activity;
pub mod agent;
pub mod agent_calls;
pub mod agent_jobs;
pub mod agent_lines;
pub mod agent_memory;
pub mod agent_moves;
mod agent_report;
pub mod agent_services;
pub mod agent_spreads;
pub mod agents;
pub mod alerts;
pub mod answers;
pub mod app_key;
mod app_memory;
pub mod app_states;
pub mod billing;
mod blobs;
pub mod bounded;
pub mod bypass;
pub mod caller;
pub mod catalog;
mod catalog_abuse;
mod catalog_access;
mod catalog_agents;
mod catalog_alerts;
mod catalog_billing;
mod catalog_blobs;
mod catalog_clouds;
mod catalog_edge;
mod catalog_env;
mod catalog_firewall;
mod catalog_github;
mod catalog_jobs;
mod catalog_logs;
mod catalog_marketplace;
mod catalog_members;
mod catalog_networks;
mod catalog_previews;
mod catalog_projects;
mod catalog_referrals;
mod catalog_runs;
mod catalog_secret_key;
mod catalog_servers;
mod catalog_storage;
mod catalog_tokens;
mod catalog_uploads;
mod catalog_webhooks;
pub mod challenges;
pub mod cli_login;
pub mod clouds;
mod conform;
pub mod demo;
pub mod deployments;
pub mod diagnosis;
pub mod disk;
pub mod domains;
pub mod edge;
pub mod effect;
pub mod env;
pub mod errors;
pub mod firewall;
pub mod full_metrics;
pub mod github;
pub mod gone_builds;
pub mod hygiene;
pub mod idempotency;
pub mod identity;
pub mod import;
pub mod jobs;
mod jwt;
pub mod keyless_mcp;
pub mod logs;
pub mod marketplace;
pub mod mcp;
pub mod mcp_annotations;
pub mod mcp_apps;
pub mod mcp_elicitation;
mod mcp_newest;
mod mcp_request;
pub mod mcp_revision;
pub mod mcp_skills;
pub mod mcp_tasks;
mod mcp_words;
pub mod members;
pub mod metrics;
pub mod moves;
pub mod networks;
pub mod openapi;
pub mod operations;
pub mod preview;
mod previews;
pub mod projects;
pub mod read_only;
pub mod referrals;
mod router_files;
pub mod router_grant;
pub mod routing_limits;
pub mod runs;
mod schemas;
pub mod seals;
pub mod secret_key;
pub mod secrets;
mod server_views;
pub mod share;
pub mod site_marketplace_catalog;
pub mod smoke;
pub mod standing_in;
pub mod stopped;
pub mod storage;
pub mod timeline;
pub mod tls_status;
pub mod tokens;
pub mod typescript;
pub mod uploads;
pub mod uptime;
mod version;
pub mod wake;
pub mod webhooks;
pub mod weft_lines;
pub mod whole_log;
mod work;
mod work_needs;

pub use abuse::{AbuseView, ReportDismissed, ReportView, Restored, SaidView, TakeDown, TakedownView};
pub use access::{AccessView, ChangeAccess, ProjectAccess, ProtectProduction, SetPrivate};
pub use activity::ActivityView;
pub use agent::{
    AGENT_ROUTES, AgentHello, AppsSilent, AssignedJob, Claimed, HostRoute, MAX_HOLD_SECONDS, MissingBuild,
    RouteEnvironment, RouterLoad, RoutesFor, RoutingTable, SERVER_KEY_HEADER, Upstreams, WEBHOOK_ROUTES,
    WentBack, Work,
};
pub use agent_calls::{
    CALLERS_FILE, CALLERS_HELD_FILE, CallNetwork, CallProject, CallServer, CallerPort, CallerPorts, Calls,
    ForwardingServer, InternalApp, ROUTER_KEY_FILE, ServiceCallerPort,
};
pub use agent_jobs::{AssignedDelivery, Deliveries, DeliveryClaim, DeliveryReport, MOST_DELIVERING};
pub use agent_lines::LinesFrom;
pub use agent_moves::{MoveReached, MoveReport, RouteMove};
pub use agent_report::Report;
pub use agent_services::{
    AgentService, AgentServices, AssignedServiceWork, EndedServiceWork, ReportedService, RoutedService,
    RoutedServices, SERVICE_PORTS_FILE, ServiceAddress, ServiceCaller, ServiceCheck, ServiceLimits,
    ServiceLink, ServicePorts, ServiceState, ServiceTask, ServiceWorkEnd, ServicesReport, StartStep,
};
pub use agent_spreads::RouteServer;
pub use agents::{RolloutView, RouterApartView, StuckView, TookView, Update};
pub use alerts::{
    AddAlertAddress, AlertAddressAdded, AlertAddressRemoved, AlertAddressView, AlertSettingsView,
    UpdateAlertSettings,
};
pub use app_key::{AppKeyRotated, AppKeyView};
pub use app_memory::{AppMemoryView, MemoryView};
pub use app_states::{
    APPS_ROUTE, AppView, AppsReport, OverMemoryView, ReportedApp, RoomView, SeenApp, StatesView,
};
pub use billing::{BillingView, CheckoutLink, PortalLink};
pub use blobs::{
    BlobList, BlobListQuery, BlobPathQuery, BlobRemoved, BlobUrlQuery, BlobView, SignedBlob, UploadBlob,
};
pub use bounded::{Batch, First, LONGEST_LINE, List, MOST_AT_ONCE, Text};
pub use bypass::{
    BYPASS_COOKIE, BYPASS_HEADER, BypassCreated, BypassDigest, BypassList, BypassRevoked, BypassView,
    CreateBypass, SET_BYPASS_COOKIE_HEADER,
};
pub use caller::{CALLER_HEADER, CallerClaims};
pub use catalog::OPERATIONS;
pub use cli_login::{CLI_TOKEN_PATH, CliCodeUse, CliSignedIn};
pub use clouds::{
    CloudDisconnected, CloudServerCreated, CloudServerDestroyed, CloudView, ConnectCloud, ListSizes,
    SetLimit, SetScaling, SetSize, SizeView, SizesView, token_variable,
};
pub use deployments::{
    DeployPlan, DeploymentStatus, DeploymentView, Domains, RunsOnView, StartDeploy, internal_url, url_of,
};
pub use diagnosis::{AgentHealth, BucketNamed, DIAGNOSIS_ACTIVITY, PlacedApp, ServerDiagnosis, StorageKept};
pub use disk::{AppDiskWrites, DiskReport};
pub use domains::{AddDomain, DomainList, DomainRecord, DomainRemoved, DomainTarget, DomainView};
pub use edge::{EdgeAt, EdgePass, EdgeRole, EdgeShown, EdgeView, EnableEdge};
pub use env::{
    CopyEnv, EnvChanged, EnvCopied, EnvExported, EnvList, EnvValues, EnvVarView, ExportEnv, RedeployView,
    SetEnv, UnsetEnv,
};
pub use errors::{ApiError, ErrorCode};
pub use firewall::{
    ChangeIpRule, FirewallView, IpRuleView, ProjectFirewall, RateLimitView, SetCloudflare, SetRateLimit,
};
pub use full_metrics::{
    BUSIEST_ROUTES, DEFAULT_METRICS_MINUTES, FullMetrics, KEPT_METRICS_DAYS, LONGEST_METRICS_MINUTES,
    METRICS_DIR, METRICS_PATH, MetricsPoint, RouteTotals, SLOWEST_REQUESTS, SlowRequest, busiest,
    metrics_step,
};
pub use github::{GitHubRepositories, GitHubRepository};
pub use hygiene::{
    CveSummaryView, DiskUseView, HYGIENE_ROUTE, HygienePayload, HygieneReport, HygieneView, SshGuardView,
};
pub use idempotency::{IDEMPOTENCY_KEY_ARGUMENT, IDEMPOTENCY_KEY_HEADER, REPLAYED_HEADER};
pub use identity::{
    IDENTITY_HEADER, IDENTITY_ISSUER, IDENTITY_KEY_FILE, IDENTITY_KEY_VARIABLE, IDENTITY_SECONDS,
    VisitorClaims,
};
pub use import::{ImportReport, ImportVercel};
pub use jobs::{EnqueueJob, JobList, JobView, LastDeliveryView};
pub use logs::{ACCESS_LOG_DIR, ACCESS_PROCESS, AgentLogLine, LogBatch, LogLineView, LogView, SentLine};
pub use marketplace::{
    DeleteMarketplaceService, LinkMarketplaceService, MarketplaceBackupConfigBody, MarketplaceBackupView,
    MarketplaceCatalogItem, MarketplaceLastBackup, MarketplaceLetGo, MarketplaceRewired,
    MarketplaceServiceDeleted, MarketplaceServiceView, ProvisionMarketplaceService,
    RestoreMarketplaceService, UnlinkMarketplaceService,
};
pub use members::{AddMember, MemberAdded, MemberList, MemberRemoved, MemberView, TEAM_HEADER, WhoAmI};
pub use metrics::{AgentMinute, FullestView, MetricBatch, MetricsView, MinuteView, RouterMinute};
pub use moves::{MoveView, ServerDrained, ServerUndrained};
pub use networks::{AddToNetwork, CreateNetwork, NetworkDeleted, NetworkView, PreviewsReachProduction};
pub use operations::{Guard, Input, Method, Operation, operation_at};
pub use preview::{
    NamedGroups, PENDING_COOKIE, PREVIEW_AUTH_PATH, PREVIEW_COOKIE, PreviewGrant, PreviewSignIn, SIGN_IN_PATH,
};
pub use previews::{PreviewRemoved, RemovePreview};
pub use projects::{CreateProject, FreezeView, ProjectDeleted, ProjectView, UpdateProject};
pub use referrals::ReferralView;
pub use router_grant::{Kept, ROUTER_GRANT_MS, RouterGrant, RouterLink, RouterLinks};
pub use routing_limits::LARGE_TABLE;
pub use runs::{RunLine, RunOutput, RunView, StartRun, run_process};
pub use secret_key::{DeploymentOnKeyBefore, SealedValues, SecretKeyView, ServerOnKeyBefore};
pub use server_views::{
    BucketKeyHeld, ConnectServer, InstallScript, InstallServer, KeyRevoked, KeyRotated, LabelServer,
    SendWeftLogs, ServerConnected, ServerInstalled, ServerRemoved, ServerView, ServerWeftLogs,
};
pub use share::{
    CreateShareLink, LONGEST_SHARE_DAYS, SHARE_COOKIE, SHARE_PATH, ShareLink, ShareLinkList,
    ShareLinkRecordView, ShareLinkRevoked, ShareLinkView,
};
pub use smoke::{
    SCREENSHOTS_DIR, SMOKE_COOKIE, SMOKE_GRANT_PARAM, SMOKE_GRANT_PURPOSE, SMOKE_GRANT_SECONDS, SmokeReport,
    screenshot_file, smoke_grant, smoke_grant_holds,
};
pub use standing_in::{MovingOverView, ReportedStandIn};
pub use stopped::{EndedProject, StopState, StopWaitsFor, StoppedChallenges, StoppedProject, StoppedView};
pub use storage::{
    AgentBucket, AgentStorage, BucketUnanswered, ConnectStorage, StoragePolicy, StorageStatus, StorageView,
};
pub use timeline::{RetryBranchView, TimelineStepView, TimelineView};
pub use tls_status::TlsHostStatus;
pub use tokens::{CreateToken, TokenCreated, TokenRevoked, TokenView};
pub use uploads::{CreateUpload, FolderArchive, UploadReceived, UploadView};
pub use uptime::{CheckView, OutageView, UptimeView};
pub use version::{VERSION, release};
pub use wake::{
    AGENT_SOCKET, AgentAnswer, AgentCommand, FROZEN_HEADER, LARGEST_LINE, LINES_SOCKET, LOCAL_KEY_FILE,
    LOCAL_KEY_HEADER, RouterLine,
};
pub use webhooks::{
    CreateWebhook, TestWebhook, UpdateWebhook, WebhookCreated, WebhookDeleted, WebhookDeliveryView,
    WebhookSecretRotated, WebhookTested, WebhookView,
};
pub use whole_log::{WHOLE_LOG_DIR, WHOLE_LOG_PATH, whole_log_line};
pub use work_needs::TooNew;
