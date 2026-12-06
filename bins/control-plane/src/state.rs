//! What every request handler shares: the ports, wired once at start.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use weft_adapter_crypto::{Ed25519Signer, Ed25519SshKeys, HmacSha256, RandomTokens};
use weft_adapter_ssh::SshShell;
use weft_application::BuildPolicy;
use weft_contracts::Domains;
use weft_domain::CloudKind;
use weft_ports::{Clock, Ids, MessageAuth, Sealer, Signer, SshKeys, Tokens};

use crate::cloud::Cloud;
use crate::config::Config;
use crate::github::SignInWithGitHub;
use crate::importer::ImportFrom;
use crate::shell::Shell;
pub use crate::stores::{AbuseOf, AutoscalingOf, InMemory, MovingOf, Postgres, StoreSet, Stores};

pub struct AppState<S: Stores> {
    pub projects: Arc<S::Projects>,
    pub deployments: Arc<S::Deployments>,
    pub jobs: Arc<S::Jobs>,
    pub servers: Arc<S::Servers>,
    pub env: Arc<S::Env>,
    pub logs: Arc<S::Logs>,
    pub custom_domains: Arc<S::Domains>,
    pub bypass_tokens: Arc<S::Bypass>,
    pub accounts: Arc<S::Accounts>,
    /// Cloud accounts and the servers made in them (decision 0021).
    pub clouds: Arc<S::Clouds>,
    /// What the platform did on its own, and why (decision 0025).
    pub activity: Arc<S::Activity>,
    /// Idempotency keys and the answers given under them (decision 0031).
    pub idempotency: Arc<S::Idempotency>,
    /// Each team's own bucket, and how one is opened to be checked (decision 0046).
    pub storage: Arc<S::Storage>,
    /// What each app did by the minute (decision 0054).
    pub metrics: Arc<S::Metrics>,
    /// Each production's uptime checks and outages (decision 0055).
    pub uptime: Arc<S::Uptime>,
    /// Each project's background jobs (decision 0057).
    pub background_jobs: Arc<S::BackgroundJobs>,
    /// The agent rollout (decision 0069).
    pub rollouts: Arc<S::Rollouts>,
    /// What each server's apps wrote to its disk (decision 0082).
    pub disk_writes: Arc<S::DiskWrites>,
    /// Each team's hosted plan (decision 0087).
    pub billing: Arc<S::Billing>,
    /// Each team's daily allowance of projects and servers (decision 0088).
    pub allowances: Arc<S::Allowances>,
    /// Reports of abuse and the projects taken down (decision 0089).
    pub reports: Arc<S::Abuse>,
    /// What a hosted control plane holds back (decision 0088): nothing, self-hosted.
    pub abuse: crate::config::AbuseSettings,
    /// Stripe and its settings, when the operator bills (decision 0087); `None` charges, asks for and refuses nothing.
    pub(crate) stripe: Option<crate::billing::Billed>,
    pub buckets: crate::buckets::Opener,
    /// The providers servers are created with, one per kind.
    pub providers: Vec<(CloudKind, Cloud)>,
    /// Issues bypass tokens and digests them: SHA-256 everywhere, since routers check the same digests.
    pub tokens: Arc<dyn Tokens>,
    /// Seals variable values before they are stored, and opens them for `env pull` and builds.
    pub sealer: Arc<dyn Sealer>,
    /// Checks GitHub's webhook signatures; `None` turns the webhook off.
    pub github_webhook: Option<Arc<dyn MessageAuth>>,
    /// Signs people in with GitHub; `None` turns sign-in off.
    pub github: Option<Arc<dyn SignInWithGitHub>>,
    /// Weft's GitHub App (decision 0045); `None` clones every repository as anyone would.
    pub(crate) weft_app: Option<crate::github_app::WeftApp>,
    /// Signs the grants that open previews; routers get its public key (decision 0014).
    pub signer: Arc<dyn Signer>,
    /// Comments each pull request's preview link with the operator's token (decision 0032); `None` comments
    /// nothing but what the GitHub App does.
    pub(crate) pull_requests: Option<Arc<dyn crate::pull_requests::CommentOnPullRequests>>,
    /// The code host the GitHub App's installations comment on, each with a token of its own (decision 0092).
    pub(crate) app_pull_requests: Option<Arc<dyn crate::pull_requests::CommentOnPullRequests>>,
    /// Reads projects from Vercel to move them here (decision 0015); `None` turns importing off.
    pub importer: Option<Arc<dyn ImportFrom>>,
    /// Asks whether an app's address is listed as phishing or malware (decision 0089); `None` asks nothing.
    pub reputation: Option<Arc<dyn crate::reputation::CheckUrls>>,
    /// Where product analytics go (decision 0028); `None` sends nothing anywhere.
    pub(crate) analytics: Option<Arc<dyn crate::analytics::Capture>>,
    /// Makes each connected server a key of its own (decision 0016).
    pub ssh_keys: Arc<dyn SshKeys>,
    /// Runs commands on connected servers over SSH, to install Weft on them.
    pub shell: Shell,
    /// Where servers download the agent and router, and which release.
    pub releases_url: String,
    pub release_version: String,
    /// How long a preview may sit idle before its server freezes it, in seconds; `None` keeps previews on.
    pub freeze_previews_after: Option<u64>,
    /// Whether someone who signs in with GitHub on no team gets a team of their own (decision 0041).
    pub open_sign_up: bool,
    /// Where browsers reach this control plane, without a trailing slash.
    pub public_url: String,
    /// The dashboard's built files (decision 0042), served at every path the API does not answer.
    pub dashboard: Option<std::path::PathBuf>,
    pub ids: Arc<dyn Ids>,
    pub clock: Arc<dyn Clock>,
    pub domains: Domains,
    pub token: String,
    /// The operator's own agent token, for agents they start by hand; `None` accepts only servers' own keys.
    pub agent_token: Option<String>,
    /// Signs and checks each server's own key (decision 0041).
    pub server_keys: Arc<dyn MessageAuth>,
    /// Signs and checks each app's own key, `WEFT_TOKEN` (decision 0057).
    pub app_keys: Arc<dyn MessageAuth>,
    pub build_policy: BuildPolicy,
    /// What held claims wait on, and how a change is made known (decision 0043).
    pub changes: crate::changes::Changes,
    /// The refusals at preview sign-in logged this minute (decision 0059).
    pub(crate) refusals: Arc<crate::refusals::Refusals>,
    /// Whether this control plane publishes Weft's names in DNS: set once the loop that keeps them starts, and
    /// what decides the record a custom domain is told to make (decision 0064).
    pub(crate) names_published: Arc<AtomicBool>,
}

impl<S: Stores> AppState<S> {
    pub fn new(
        stores: StoreSet<S>,
        ids: impl Ids + 'static,
        clock: impl Clock + 'static,
        sealer: impl Sealer + 'static,
        config: &Config,
    ) -> Self {
        let (
            projects,
            deployments,
            jobs,
            servers,
            env,
            logs,
            custom_domains,
            bypass_tokens,
            accounts,
            clouds,
            activity,
            idempotency,
            storage,
            metrics,
            uptime,
            background_jobs,
            rollouts,
            disk_writes,
            billing,
            allowances,
            reports,
        ) = stores;
        Self {
            projects: Arc::new(projects),
            deployments: Arc::new(deployments),
            jobs: Arc::new(jobs),
            servers: Arc::new(servers),
            env: Arc::new(env),
            logs: Arc::new(logs),
            custom_domains: Arc::new(custom_domains),
            bypass_tokens: Arc::new(bypass_tokens),
            accounts: Arc::new(accounts),
            clouds: Arc::new(clouds),
            activity: Arc::new(activity),
            idempotency: Arc::new(idempotency),
            storage: Arc::new(storage),
            metrics: Arc::new(metrics),
            uptime: Arc::new(uptime),
            background_jobs: Arc::new(background_jobs),
            rollouts: Arc::new(rollouts),
            disk_writes: Arc::new(disk_writes),
            billing: Arc::new(billing),
            allowances: Arc::new(allowances),
            reports: Arc::new(reports),
            abuse: config.abuse,
            stripe: None,
            buckets: crate::buckets::Opener::S3 { private: config.private_buckets },
            providers: crate::cloud::providers(&config.cloud_apis),
            tokens: Arc::new(RandomTokens),
            sealer: Arc::new(sealer),
            github_webhook: None,
            github: None,
            weft_app: None,
            signer: Arc::new(Ed25519Signer::ephemeral()),
            importer: None,
            reputation: None,
            pull_requests: None,
            app_pull_requests: None,
            analytics: None,
            ssh_keys: Arc::new(Ed25519SshKeys),
            shell: Shell(Arc::new(SshShell)),
            releases_url: config.releases_url.clone(),
            release_version: config.release_version.clone(),
            freeze_previews_after: config.freeze_previews_after,
            open_sign_up: config.open_sign_up,
            public_url: config.public_url.clone(),
            dashboard: config.dashboard_dir.clone(),
            ids: Arc::new(ids),
            clock: Arc::new(clock),
            domains: domains_of(config),
            token: config.token.clone(),
            agent_token: config.agent_token.clone(),
            server_keys: Arc::new(HmacSha256::ephemeral()),
            app_keys: Arc::new(HmacSha256::ephemeral()),
            build_policy: BuildPolicy::default(),
            changes: crate::changes::Changes::default(),
            refusals: Arc::default(),
            names_published: Arc::default(),
        }
    }
}

impl<S: Stores> Clone for AppState<S> {
    fn clone(&self) -> Self {
        Self {
            projects: Arc::clone(&self.projects),
            deployments: Arc::clone(&self.deployments),
            jobs: Arc::clone(&self.jobs),
            servers: Arc::clone(&self.servers),
            env: Arc::clone(&self.env),
            logs: Arc::clone(&self.logs),
            custom_domains: Arc::clone(&self.custom_domains),
            bypass_tokens: Arc::clone(&self.bypass_tokens),
            accounts: Arc::clone(&self.accounts),
            clouds: Arc::clone(&self.clouds),
            activity: Arc::clone(&self.activity),
            idempotency: Arc::clone(&self.idempotency),
            storage: Arc::clone(&self.storage),
            metrics: Arc::clone(&self.metrics),
            uptime: Arc::clone(&self.uptime),
            background_jobs: Arc::clone(&self.background_jobs),
            rollouts: Arc::clone(&self.rollouts),
            disk_writes: Arc::clone(&self.disk_writes),
            billing: Arc::clone(&self.billing),
            allowances: Arc::clone(&self.allowances),
            reports: Arc::clone(&self.reports),
            abuse: self.abuse,
            stripe: self.stripe.clone(),
            buckets: self.buckets.clone(),
            providers: self.providers.clone(),
            tokens: Arc::clone(&self.tokens),
            sealer: Arc::clone(&self.sealer),
            github_webhook: self.github_webhook.clone(),
            github: self.github.clone(),
            weft_app: self.weft_app.clone(),
            signer: Arc::clone(&self.signer),
            importer: self.importer.clone(),
            reputation: self.reputation.clone(),
            pull_requests: self.pull_requests.clone(),
            app_pull_requests: self.app_pull_requests.clone(),
            analytics: self.analytics.clone(),
            ssh_keys: Arc::clone(&self.ssh_keys),
            shell: self.shell.clone(),
            releases_url: self.releases_url.clone(),
            release_version: self.release_version.clone(),
            freeze_previews_after: self.freeze_previews_after,
            open_sign_up: self.open_sign_up,
            public_url: self.public_url.clone(),
            dashboard: self.dashboard.clone(),
            ids: Arc::clone(&self.ids),
            clock: Arc::clone(&self.clock),
            domains: self.domains.clone(),
            token: self.token.clone(),
            agent_token: self.agent_token.clone(),
            server_keys: Arc::clone(&self.server_keys),
            app_keys: Arc::clone(&self.app_keys),
            build_policy: self.build_policy,
            changes: self.changes.clone(),
            refusals: Arc::clone(&self.refusals),
            names_published: Arc::clone(&self.names_published),
        }
    }
}

impl<S: Stores> std::fmt::Debug for AppState<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState").field("domains", &self.domains).finish_non_exhaustive()
    }
}

/// Weft's own domains, as the operator set them.
fn domains_of(config: &Config) -> Domains {
    Domains { platform: config.platform_domain.clone(), previews: config.previews_domain.clone() }
}
