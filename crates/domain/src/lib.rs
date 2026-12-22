//! Weft's domain: the nouns and state machines every other crate builds on.
//!
//! Nothing here performs I/O or awaits anything. A rule that can be decided from values alone lives here,
//! so it can be tested in microseconds and mirrored by the TLA+ specs in `specs/tla`.

pub mod abuse;
pub mod access;
pub mod account;
pub mod activity;
pub mod address;
pub mod agent_token;
pub mod alert_confirmations;
pub mod alert_fatigue;
pub mod alert_settings;
pub mod alerts;
pub mod alias;
pub mod allowance;
pub mod analytics;
pub mod api_functions;
pub mod api_routes;
pub mod app_key;
pub mod app_ports;
pub mod app_states;
pub mod autoscale;
pub mod autoscale_load;
mod autoscale_spread;
mod autoscale_words;
pub mod background_job;
pub mod base64url;
pub mod billing;
pub mod blob;
pub mod bucket;
mod bucket_away;
pub mod bucket_policy;
pub mod build_cache;
pub mod build_headroom;
pub mod build_output;
pub mod build_system;
pub mod bun;
pub mod call_key;
pub mod canonical_domain;
pub mod certificate_orders;
pub mod cli_code;
pub mod cloud;
pub mod cloud_tag;
pub mod cloudflare;
pub mod commit_note;
mod condition_check;
pub mod config_warning;
pub mod connect;
pub mod container_network;
pub mod cookie_site;
pub mod cron;
pub mod custom_domain;
pub mod default_routes;
mod deploy_regex;
pub mod deploy_spec;
pub mod discount;
pub mod disk_floor;
pub mod disk_writes;
pub mod dns;
pub mod dns_challenge;
pub mod domain_proof;
pub mod domain_record;
pub mod domain_status;
mod dotenv;
pub mod edge;
pub mod env;
pub mod failover;
pub mod firewall;
pub mod freeze;
pub mod function_limits;
pub mod gatsby;
pub mod git_ref;
pub mod github;
pub mod github_app;
pub mod github_ids;
pub mod glob;
pub mod grantee;
pub mod held;
pub mod host_tls;
pub mod hostname;
pub mod hygiene;
pub mod hygiene_apt;
pub mod hygiene_parse;
pub mod hygiene_sshd;
pub mod idempotency;
pub mod ids;
pub mod image_config;
pub mod images;
pub mod install_key;
pub mod ip_net;
pub mod job;
pub mod lifecycle;
pub mod limits;
mod local_env;
pub mod local_path;
mod lockdown;
pub mod machine_id;
pub mod markdown;
pub mod marketplace;
pub mod metric_route;
pub mod metrics;
pub mod moves;
pub mod names;
pub mod negotiation;
pub mod network;
pub mod never_served;
pub mod oauth;
pub mod one_line;
pub mod output_conditions;
pub mod output_directory;
pub mod output_within;
pub mod placement;
pub mod prebuild;
pub mod prerender;
pub mod preset;
mod price;
pub mod processes;
pub mod project;
pub mod project_build;
pub mod rate_counts;
pub mod redeploys;
pub mod referral;
pub mod related_projects;
pub mod remote_images;
pub mod replicas;
pub mod reputation;
mod request_host;
pub mod revision;
pub mod rollout;
pub mod route_env;
pub mod route_pattern;
pub mod route_table;
pub mod routing;
pub mod run;
pub mod run_timeline;
pub mod running;
pub mod server;
pub mod server_key;
pub mod server_phase;
pub mod serves;
pub mod session;
pub mod share_links;
pub mod sign_up;
pub mod site_program;
pub mod smoke;
pub mod spreads;
pub mod storage;
pub mod text;
pub mod time;
pub mod toolchain;
pub mod transforms;
pub mod upload;
pub mod uptime;
pub mod url_style;
pub mod vercel_env;
pub mod vercel_routes;
pub mod version_range;
pub mod wake;
pub mod webhook_events;
pub mod webhook_sign;
pub mod webhook_url;
pub mod webhooks;

#[cfg(test)]
mod stored_text_tests;

pub use access::{
    AccessPolicy, AllowedBy, BypassToken, Decision, Denied, Environment, GitHubIdentity, MAX_BYPASS_TOKENS,
    TokenScope, Visitor, decide,
};
pub use account::{
    AgentGrant, ApiToken, Caller, Invitation, Member, Membership, PERSONAL_TOKEN_DAYS, REFRESH_WINDOW,
    SignedIn, Through, personal_token_expires,
};
pub use activity::Activity;
pub use address::is_public;
pub use agent_token::{
    AgentScope, DEFAULT_DAYS, MOST_DAYS, Needs, Reach, Refused, TokenError, allows, check_token_name,
    expires_at,
};
pub use alert_confirmations::{CONFIRMATIONS_KEPT, ConfirmationsSent};
pub use alert_fatigue::{
    ACME_TLS_GRACE, ALERT_BURST_WINDOW, ALERT_FLAP_COOLDOWN, ALERTS_PER_BURST, DEFAULT_DOWNTIME_ALERT_DELAY,
    DEPLOY_ALERT_GRACE, MAX_DOWNTIME_ALERT_DELAY, MIN_DOWNTIME_ALERT_DELAY, OFFLINE_ALERT_AFTER,
    PLANNED_MAINTENANCE_GRACE, burst_digest_entry, burst_digest_key, clamp_downtime_delay, coalesce_offline,
    coalesce_recovery, downtime_alert_due, flap_allows, in_acme_tls_grace, in_planned_maintenance,
    incident_project, incident_server, is_burst_digest, is_connection_incident, is_tls_issuance_failure,
    is_uptime_incident, offline_alert_due, offline_alert_prefix, server_incident_key, uptime_incident_key,
};
pub use alert_settings::{ResolvedAlertPrefs, TeamAlertSettings, resolve_alert_prefs};
pub use alerts::{
    ALERT_LEASE, ALERTS_PER_HOUR, Alert, AlertAddress, AlertEnd, CONFIRM_WITHIN, EmailAddress,
    EmailAddressError, GIVE_UP_AFTER, MOST_ALERT_ADDRESSES, Mail, alert_mail, confirmation_mail, retry_in,
};
pub use alias::{AliasError, ProductionAlias, RevisionStatus};
pub use analytics::{ATTRIBUTION, Captured, funnel};
pub use api_functions::{
    API_HOST_BUN_COMMAND, API_HOST_COMMAND, API_MANIFEST, ApiConflict, ApiFunction, ApiFunctions, ApiRuntime,
    FUNCTION_HOST, OUTPUT_HOST_BUN_COMMAND, OUTPUT_HOST_COMMAND, platform_file,
};
pub use api_routes::{ApiHit, ApiRoutes, merge_query};
pub use app_key::{
    API_VARIABLE, AppAsks, AppKey, AppRefused, KEY_VARIABLE, PLAIN_VARIABLES, PROJECT_VARIABLE,
    ProductionKey, Rotation,
};
pub use app_ports::{APP_PORTS, FIREWALL_TABLE, firewall_rules};
pub use app_states::{Awake, IDLE_AFTER, Room, STOPPED_WHY, ServerApp, ServerApps, StateCounts, most_awake};
pub use autoscale::{HoldReason, Pool, PoolServer, PoolState, Scaling, ScalingPolicy, still_valid};
pub use autoscale_load::{AppLoad, Busy, ServerLoad};
pub use autoscale_spread::spreading;
pub use autoscale_words::{busy_words, explain};
pub use background_job::{
    BackgroundJob, DEFAULT_ATTEMPTS, DELIVERY_LEASE, DELIVERY_LIMIT, Delivery, DeliveryError, DeliveryState,
    JobInputError, JobPath, JobRequest, LastAnswer, MAX_ATTEMPTS, MOST_WAITING, Outcome, backoff,
};
pub use billing::{NeedsPlan, PlanStanding, PriceTiers, TeamBilling, Tier};
pub use blob::{
    BlobError, BlobPath, MOST_LISTED, MOST_PATH_BYTES, MOST_URL_LASTS, UPLOAD_LASTS, URL_LASTS, blob_prefix,
    url_lasts,
};
pub use bucket::{BucketError, BucketPlace, DEFAULT_PREFIX, StorageConnection, check_bucket_keys};
pub use bucket_away::BucketAway;
pub use bucket_policy::BucketPolicy;
pub use build_headroom::{cpu_quota_percent, memory_high_bytes, memory_max_bytes};
pub use build_output::{
    BuildOutput, FileOverride, OutputOutcome, OutputResolution, OutputRoute, OutputRoutes, OutputStep,
    RouteEntry, Walk,
};
pub use build_system::BuildSystem;
pub use bun::{BUN_MAJOR, bun_major};
pub use canonical_domain::canonical_domain;
pub use cli_code::{CliCode, CliCodeRefused};
pub use cloud::{
    CloudAccount, CloudKind, CloudKindError, CloudServer, Headroom, LARGEST_LIMIT, ScalingMode, SizeError,
    asked_size, raised,
};
pub use cloud_tag::{CLOUD_TAG, do_firewall_tags, sanitize_do_tag, team_do_tag};
pub use commit_note::{COMMIT_NOTE_BYTES, CommitNote, commit_body, commit_title, held_message};
pub use config_warning::{ConfigWarning, MOST_WARNINGS, shown_name};
pub use connect::{
    Arch, ConnectionKey, RootAccess, ServerCheck, ServerConnection, ServerFacts, SshTarget, TargetError,
    check_server,
};
pub use cookie_site::{HOST_PREFIX, PreviewSite, own_cookie, public_suffix, site};
pub use cron::{CronError, CronSchedule};
pub use custom_domain::{CustomDomain, DomainError, MOST_DOMAINS};
pub use default_routes::{DefaultRoutes, Fallback, PathHeaders};
pub use deploy_spec::{
    BranchRules, BuildHook, BuildSettings, Conditions, ConfigKind, Cron, CronTask, DeploySpec, FunctionRule,
    HeaderRule, ImageSettings, Redirect, Rewrite, RouteCondition, Service, ServiceKind, UrlStyle,
};
pub use discount::{Discount, discount_words, discounted, running};
pub use disk_floor::{DiskFloor, DiskFloorError, FreeDisk, Short, Written, grew_most};
pub use disk_writes::{DiskWrites, MOST_PLACES};
pub use dns::{RECORD_TTL_SECONDS, Zone, ZoneChange, wanted_zone, zone_changes};
pub use dns_challenge::{
    CHALLENGE_LABEL, ChallengeChange, Challenges, challenge_changes, challenge_name, is_challenge_name,
    is_challenge_value,
};
pub use domain_record::{DnsRecord, Production, RecordType, name_in_zone, points_by_address, records_for};
pub use domain_status::{DomainStatus, Pointing, Resolved, can_have_public_certificate, pointing, to_ask};
pub use dotenv::dotenv_line;
pub use edge::{EdgeRecord, Unfit};
pub use env::{EnvError, EnvName, EnvTarget, MAX_ENV_VALUE_LEN, check_env_value};
pub use firewall::{
    Firewall, FirewallChange, FirewallError, IpAction, IpRule, MAX_IP_RULES, MAX_LIMIT_REQUESTS,
    MAX_LIMIT_SECONDS, RateLimit, client_address,
};
pub use freeze::{FreezeAfter, FreezeAfterError, FreezePolicy, MAX_IDLE_MINUTES};
pub use gatsby::{GATSBY_ROUTING, GatsbyRedirect, GatsbyRouting};
pub use git_ref::{RefError, check_branch, check_commit};
pub use github::{GitHubAccount, GitHubLogin, GitHubUser, LoginError};
pub use github_app::{AccountKind, Installation, InstallationAccount, LinkRefused, RepoToken, may_link};
pub use github_ids::GitHubIds;
pub use grantee::{Grantee, GranteeError, MAX_GRANTEES};
pub use held::{Held, holder_of_address, holder_of_key};
pub use host_tls::{HostTls, SaidTls, ServerTls, TlsTrouble, TlsWhy};
pub use hostname::{
    AppName, OurDomains, PreviewLabel, ProductionLabel, app_names, preview_host, production_host, routed_as,
};
pub use hygiene::{
    CveSummary, FRESH_MS as HYGIENE_FRESH_MS, HygieneBody, HygieneCheck, HygieneStanding, ServerHygiene,
    TLS_ATTENTION_DAYS, UnattendedStanding,
};
pub use hygiene_apt::{apt_reads, apt_upgrades_itself};
pub use hygiene_parse::{
    HostFile, apt_check, cert_days_left, nft_has_table, reboot_required, ufw_active, unattended_standing,
    updates_available,
};
pub use hygiene_sshd::sshd_takes_passwords;
pub use idempotency::{IdempotencyKeyError, IdempotencyScope, KEY_KEPT_FOR, check_idempotency_key};
pub use ids::{
    BackgroundJobId, BackupId, InvalidId, JobId, MoveId, ProjectId, RevisionId, ServerId, ServiceId,
    ServiceWorkId, TeamId, UploadId,
};
pub use image_config::ImageConfig;
pub use images::{
    DEFAULT_QUALITY, DEFAULT_SIZES, ImageFormat, ImageRequest, ImageRequestError, ImageSource, answer_format,
    image_request,
};
pub use install_key::{InstallKey, InstallStamps};
pub use ip_net::{IpNet, IpNetError, canonical, rate_key};
pub use job::{
    Job, JobKind, JobState, Lease, LeaseError, MOST_WAITING_JOBS, RAN_TOO_LONG, REBUILD_ROUND, Rebuild,
    STOPPED_RESPONDING,
};
pub use lifecycle::{AppState, IllegalTransition, LifecycleEvent, RequestHandling};
pub use limits::AppLimits;
pub use local_env::LocalEnv;
pub use local_path::LocalPath;
pub use lockdown::{KERNEL_SETTINGS, LOCKDOWN_TABLE, SECURITY_UPDATES, SSH_BY_KEY, lockdown_rules};
pub use machine_id::{MachineId, MachineIdError};
pub use markdown::{CommentMarker, KeptComment, Markdown};
pub use metric_route::{OTHER_ROUTES, metric_route, shortened};
pub use metrics::{Latencies, MinuteTotals};
pub use moves::{
    FORWARD_WINDOW, Move, MoveCause, MoveEvent, MovePart, MovePhase, START_DEADLINE, SWITCH_DEADLINE,
};
pub use names::{
    BranchLabel, MAX_BRANCH_LEN, MAX_PROJECT_LEN, NameError, ProjectSlug, SCOPE_LEN, is_project_scope,
    project_scope,
};
pub use never_served::never_served;
pub use one_line::{Cut, OneLine, SaidReason, SaidVersion, cut_to};
pub use output_conditions::{ConditionField, ConditionValue, OutputCondition, Seen};
pub use output_directory::{OutputDirectory, OutputDirectoryError};
pub use output_within::OutputWithin;
pub use placement::{
    LabelError, Need, NoPlacement, PREVIEW_MEMORY_MB, PRODUCTION_MEMORY_MB, Placement, ServerCapacity,
    ServerLabel, capacities, place,
};
pub use prebuild::{build_server_online, builds_for_others, built_on, hands_builds_over, prebuild_failed};
pub use prerender::{BYPASS_COOKIE, Freshness, Prerender, REVALIDATE_HEADER, kept_header, kept_status};
pub use preset::{FUNCTIONS_PRELOAD, NITRO_SERVER, Preset, SERVER_HOST};
pub use price::MonthlyPrice;
pub use processes::{ProcessError, is_process_name};
pub use project::{
    DEFAULT_PRODUCTION_BRANCH, Project, RepoError, RepoRef, RootDirectory, RootDirectoryError,
};
pub use project_build::{
    BuildSetting, DOCKERFILE_NONE, MOST_COMMAND_CHARS, MOST_DOCKERFILE_CHARS, MOST_NODE_VERSION_CHARS,
    NODE_VERSION_AUTO, ProjectBuild, ProjectBuildError,
};
pub use rate_counts::RateCounts;
pub use referral::{
    CODE_LEN, CODE_MAX, CODE_MIN, InvalidReferralCode, Referral, ReferralCode, ReferralStanding,
    ReferralStats, is_referral_code, is_self_referral, mint_code, referral_code_of, reward_cents, share_link,
    share_path,
};
pub use related_projects::{MOST_RELATED, Related, RelatedProject, related_projects};
pub use remote_images::{RemotePattern, RemoteUrl};
pub use replicas::{
    Answers, Learnt, MIN_ANSWERED, MOST_REPLICAS, ReplicaDecision, SCALE_IN_AFTER, SLOWER_FLOOR,
    TARGET_IN_FLIGHT, fewer_would_do, replicas_for,
};
pub use request_host::RequestHost;
pub use revision::{BuildEnd, Revision, StatusChangeRefused};
pub use rollout::{
    Health, Instruction, LISTENING_GAP_SECONDS, Listening, Moved, QUIET_SECONDS, Rollout, RolloutError,
    Stage, TAKE_WITHIN_SECONDS, Taken, cohort,
};
pub use route_pattern::{Captures, PathPattern, PatternError, fill};
pub use route_table::{Resolution, RouteOutcome, RouteRequest, RouteTable};
pub use routing::{RouterAction, route};
pub use run::{InvalidCommand, LONGEST_COMMAND, RUN_ATTEMPTS, RunCommand, RunEnd, RunState};
pub use run_timeline::{
    MAX_PROGRESS_LINE, ProgressEvent, RetryBranch, RunKind, RunTimeline, StepState, TimelineStep,
    deploy_timeline, elapsed_words, parse_progress_line, provision_timeline, timeline_of,
};
pub use running::{RUNNING_LIST_LIMIT, Running, Site, Worker};
pub use server::{
    AgentReport, Connection, OFFLINE_AFTER, OfflineApps, ServerRecord, Standing, Tell, came_back,
    went_offline,
};
pub use server_key::ServerKey;
pub use server_phase::{
    BOOT_DEADLINE, RESERVATION_SETTLES, ServerEvent, ServerPhase, kept_unlisted, lost, machine_name,
    phase_of, settles_in, unsettled,
};
pub use serves::Serves;
pub use session::{Revocations, SESSION_LENGTH, Session, SessionCheck, check_session};
pub use share_links::{MAX_SHARE_LINKS, REVOKED_NAMED_FOR, Revocation, ShareLinkRecord};
pub use sign_up::{TooNew, old_enough};
pub use site_program::{ProgramAsk, ProgramVersion, ProgramVersionError, SiteProgram};
pub use smoke::{InvalidScreenshotToken, LONGEST_SMOKE_NOTE, SCREENSHOT_PATH, ScreenshotToken, SmokeTest};
pub use spreads::{LEAVE_WINDOW, NoSpread, Spread, SpreadEvent, SpreadPhase};
pub use storage::{BucketArea, KeyError, ObjectKey};
pub use text::{Text, kept, kept_chars, without_nul};
pub use time::{CLOCK_AHEAD, Timestamp};
pub use toolchain::{
    DEFAULT_NODE_MAJOR, ManagerAsk, ManagerTool, ManagerVersion, NodeAsk, NodeRelease, NodeWanted, Toolchain,
    ToolchainAsk, choose_node, node_platform, pnpm_for_lockfile,
};
pub use transforms::{KeyTest, Transform, TransformKey, TransformOp, TransformScope};
pub use upload::{Upload, UploadPlace, UploadRefused};
pub use uptime::{
    Applied, CHECK_MINUTE_MS, CHECK_TIMEOUT, Check, DOWN_AFTER, Found, KEPT_OUTAGES, KEPT_UPTIME_CHECKS,
    Outage, UPTIME_USER_AGENT, UptimeChange, UptimeStanding, UptimeStatus, answered, check_minute,
    in_minutes,
};
pub use url_style::canonical_path;
pub use vercel_env::{DeployUrls, VercelEnv, env_prefix, prefixed, previous_commit};
pub use vercel_routes::{HighRedirect, HighRewrite, RefusedSource, Transformed, transformed};
pub use version_range::{Range, RangeError, Version};
pub use wake::{AppMode, IllegalModeChange, ModeEvent, next_mode, should_freeze};
pub use webhook_events::{
    MOST_WEBHOOK_DELIVERIES_WAITING, MOST_WEBHOOKS, WEBHOOK_DELIVERIES_KEPT, WEBHOOK_GIVE_UP_AFTER,
    WEBHOOK_LEASE, WEBHOOK_POST_WITHIN, WebhookEventRefused, WebhookEventType, webhook_retry_after,
};
pub use webhook_sign::{
    WEBHOOK_ID_HEADER, WEBHOOK_SIGNATURE_HEADER, WEBHOOK_TIMESTAMP_HEADER, msg_id_fits, signed_content,
    v1_signature_header,
};
pub use webhook_url::{WebhookUrl, WebhookUrlError};
pub use webhooks::{
    WebhookChange, WebhookDelivery, WebhookDeliveryEnd, WebhookDeliveryStatus, WebhookEndpoint,
    WebhookEndpointId, event_payload,
};
