//! What every request handler shares: the ports, wired once at start.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use weft_adapter_crypto::{Ed25519Signer, Ed25519SshKeys, HmacSha256, RandomTokens};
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

/// What every handler and loop of the control plane works with, shared: a copy of it is one pointer. Each route and each
/// layer around it holds one, and each request makes more: when each copied every name, address and token in it, that
/// was half of what a short answer took, and 12 MB of every control plane the scenarios run.
pub struct AppState<S: Stores>(Arc<Parts<S>>);

impl<S: Stores> Clone for AppState<S> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<S: Stores> Deref for AppState<S> {
    type Target = Parts<S>;

    fn deref(&self) -> &Parts<S> {
        &self.0
    }
}

/// Changed as it is put together, before anything shares it. One that is shared already is copied, and the copy changed.
impl<S: Stores> DerefMut for AppState<S> {
    fn deref_mut(&mut self) -> &mut Parts<S> {
        Arc::make_mut(&mut self.0)
    }
}

/// What [`AppState`] shares.
pub struct Parts<S: Stores> {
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
    /// Folders uploaded to deploy (decision 0096).
    pub uploads: Arc<S::Uploads>,
    /// What each server last said of the apps it serves (decision 0097).
    pub app_states: Arc<S::AppStates>,
    pub networks: Arc<S::Networks>,
    /// Marketplace services and BYO-S3 backups (decision 0214).
    pub marketplace: Arc<S::Marketplace>,
    /// A record of each share link made (decision 0186).
    pub share_links: Arc<S::ShareLinks>,
    /// How many times each project's production key was rotated, and what each revision was given (decision 0187).
    pub production_keys: Arc<S::AppKeys>,
    /// Personal referral codes and attributed signups (decision 0197).
    pub referrals: Arc<S::Referrals>,
    /// Server Hygiene & Patch Status (decision 0212).
    pub hygiene: Arc<S::Hygiene>,
    /// The archives of folders in this control plane's memory now, and what they may take of it together.
    pub(crate) archives: Arc<crate::archives::Archives>,
    /// Outbound Standard Webhooks (decision 0209).
    pub webhooks: Arc<S::Webhooks>,
    /// Signs their deliveries and POSTs them.
    pub(crate) webhook_sending: crate::hooks::Sending,
    /// What a hosted control plane holds back (decision 0088): nothing, self-hosted.
    pub abuse: crate::config::AbuseSettings,
    /// When each caller, team and server may next call the API (decision 0184): this control plane's own count.
    pub(crate) api_counts: Arc<crate::api_limits::ApiCounts>,
    /// What each caller, team and visitor has had it do this minute, beside its calls (`crate::quotas`).
    pub(crate) quotas: Arc<crate::quotas::Quotas>,
    /// Which callers' refusals of which operations went into the activity log in the last minute (decision 0190).
    pub(crate) refusals_written: Arc<crate::api_limits::ApiCounts>,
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
    /// Checks where each custom domain stands, as a visitor finds it (decision 0098); `None` says nothing of it.
    pub domain_checks: Option<crate::domain_checks::DomainChecking>,
    /// The relay alerts are mailed through (decision 0100); `None` mails nothing, and alerts stay in the log.
    pub(crate) mailer: Option<Arc<dyn crate::alerts::SendMail>>,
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
    /// Public MCP host (`WEFT_MCP_URL`), when set: same `/v1/mcp`, Host-aware OAuth (decision 0213).
    pub mcp_url: Option<String>,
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
    /// Signs the record a team publishes to prove a custom domain is its own (decision 0182).
    pub domain_proofs: Arc<dyn MessageAuth>,
    /// Makes the fingerprints idempotency keys are kept with, of requests that may hold a secret (decision 0031).
    pub fingerprints: Arc<dyn MessageAuth>,
    /// Signs what an MCP client is given to bring back: the state of a question, and a task's name (decision 0238).
    pub mcp_states: Arc<dyn MessageAuth>,
    /// The keys `WEFT_SECRET_KEY` and the key beside it while it changes derive (decision 0176), which the sealer, the
    /// signer and the keys of servers and apps stand in; `None` without a secret key.
    pub secret_keys: Option<Arc<crate::secret_keys::SecretKeys>>,
    pub build_policy: BuildPolicy,
    /// What held claims wait on, and how a change is made known (decision 0043).
    pub changes: crate::changes::Changes,
    /// The refusals at preview sign-in logged this minute (decision 0059).
    pub(crate) refusals: Arc<crate::refusals::Refusals>,
    /// Whether this control plane publishes Weft's names in DNS: set once the loop that keeps them starts, and
    /// what decides the record a custom domain is told to make (decision 0064).
    pub(crate) names_published: Arc<AtomicBool>,
    /// Whether the operator has left the previews wildcard on (decision 0101): offered only where names are also
    /// published and sign-up is closed (`weft_application::Wildcard`).
    pub preview_wildcard: bool,
    /// The values of DNS-01 challenges this control plane's publisher holds, as its last names pass left them: what
    /// an agent asking for one to be published waits on.
    pub(crate) challenges_published: Arc<tokio::sync::watch::Sender<weft_domain::Challenges>>,
    /// The apps failed servers hold for want of a server, as the last failover pass left them (decision 0177).
    pub(crate) stranded: Arc<crate::stranded::Stranded>,
}

impl<S: Stores> AppState<S> {
    pub fn new(
        stores: StoreSet<S>,
        ids: impl Ids + 'static,
        clock: impl Clock + 'static,
        sealer: impl Sealer + 'static,
        config: &Config,
    ) -> Self {
        // Each store has a type of its own, so a field taken from the wrong place does not compile.
        Self(Arc::new(Parts {
            projects: Arc::new(stores.0),
            deployments: Arc::new(stores.1),
            jobs: Arc::new(stores.2),
            servers: Arc::new(stores.3),
            env: Arc::new(stores.4),
            logs: Arc::new(stores.5),
            custom_domains: Arc::new(stores.6),
            bypass_tokens: Arc::new(stores.7),
            accounts: Arc::new(stores.8),
            clouds: Arc::new(stores.9),
            activity: Arc::new(stores.10),
            idempotency: Arc::new(stores.11),
            storage: Arc::new(stores.12),
            metrics: Arc::new(stores.13),
            uptime: Arc::new(stores.14),
            background_jobs: Arc::new(stores.15),
            rollouts: Arc::new(stores.16),
            disk_writes: Arc::new(stores.17),
            billing: Arc::new(stores.18),
            allowances: Arc::new(stores.19),
            reports: Arc::new(stores.20),
            uploads: Arc::new(stores.21),
            app_states: Arc::new(stores.22),
            networks: Arc::new(stores.23),
            marketplace: Arc::new(stores.24),
            share_links: Arc::new(stores.25),
            production_keys: Arc::new(stores.26),
            referrals: Arc::new(stores.27),
            hygiene: Arc::new(stores.28),
            archives: Arc::default(),
            webhooks: Arc::new(stores.29),
            webhook_sending: crate::hooks::Sending::new(),
            abuse: config.abuse,
            api_counts: Arc::default(),
            quotas: Arc::default(),
            refusals_written: Arc::default(),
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
            domain_checks: None,
            pull_requests: None,
            app_pull_requests: None,
            mailer: None,
            analytics: None,
            ssh_keys: Arc::new(Ed25519SshKeys),
            shell: Shell::over_ssh(config.private_ssh),
            releases_url: config.releases_url.clone(),
            release_version: config.release_version.clone(),
            freeze_previews_after: config.freeze_previews_after,
            open_sign_up: config.open_sign_up,
            public_url: config.public_url.clone(),
            mcp_url: config.mcp_url.clone(),
            dashboard: config.dashboard_dir.clone(),
            ids: Arc::new(ids),
            clock: Arc::new(clock),
            domains: domains_of(config),
            token: config.token.clone(),
            agent_token: config.agent_token.clone(),
            server_keys: Arc::new(HmacSha256::ephemeral()),
            app_keys: Arc::new(HmacSha256::ephemeral()),
            domain_proofs: Arc::new(HmacSha256::ephemeral()),
            fingerprints: Arc::new(HmacSha256::ephemeral()),
            mcp_states: Arc::new(HmacSha256::ephemeral()),
            secret_keys: None,
            build_policy: BuildPolicy::default(),
            changes: crate::changes::Changes::default(),
            refusals: Arc::default(),
            names_published: Arc::default(),
            preview_wildcard: config.preview_wildcard,
            challenges_published: Arc::new(tokio::sync::watch::Sender::new(weft_domain::Challenges::new())),
            stranded: Arc::default(),
        }))
    }
}

impl<S: Stores> Clone for Parts<S> {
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
            uploads: Arc::clone(&self.uploads),
            app_states: Arc::clone(&self.app_states),
            networks: Arc::clone(&self.networks),
            marketplace: Arc::clone(&self.marketplace),
            share_links: Arc::clone(&self.share_links),
            production_keys: Arc::clone(&self.production_keys),
            referrals: Arc::clone(&self.referrals),
            hygiene: Arc::clone(&self.hygiene),
            archives: Arc::clone(&self.archives),
            webhooks: Arc::clone(&self.webhooks),
            webhook_sending: self.webhook_sending.clone(),
            abuse: self.abuse,
            api_counts: Arc::clone(&self.api_counts),
            quotas: Arc::clone(&self.quotas),
            refusals_written: Arc::clone(&self.refusals_written),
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
            domain_checks: self.domain_checks.clone(),
            pull_requests: self.pull_requests.clone(),
            app_pull_requests: self.app_pull_requests.clone(),
            mailer: self.mailer.clone(),
            analytics: self.analytics.clone(),
            ssh_keys: Arc::clone(&self.ssh_keys),
            shell: self.shell.clone(),
            releases_url: self.releases_url.clone(),
            release_version: self.release_version.clone(),
            freeze_previews_after: self.freeze_previews_after,
            open_sign_up: self.open_sign_up,
            public_url: self.public_url.clone(),
            mcp_url: self.mcp_url.clone(),
            dashboard: self.dashboard.clone(),
            ids: Arc::clone(&self.ids),
            clock: Arc::clone(&self.clock),
            domains: self.domains.clone(),
            token: self.token.clone(),
            agent_token: self.agent_token.clone(),
            server_keys: Arc::clone(&self.server_keys),
            app_keys: Arc::clone(&self.app_keys),
            domain_proofs: Arc::clone(&self.domain_proofs),
            fingerprints: Arc::clone(&self.fingerprints),
            mcp_states: Arc::clone(&self.mcp_states),
            secret_keys: self.secret_keys.clone(),
            build_policy: self.build_policy,
            changes: self.changes.clone(),
            refusals: Arc::clone(&self.refusals),
            names_published: Arc::clone(&self.names_published),
            preview_wildcard: self.preview_wildcard,
            challenges_published: Arc::clone(&self.challenges_published),
            stranded: Arc::clone(&self.stranded),
        }
    }
}

impl<S: Stores> std::fmt::Debug for AppState<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<S: Stores> std::fmt::Debug for Parts<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState").field("domains", &self.domains).finish_non_exhaustive()
    }
}

/// Weft's own domains, as the operator set them.
fn domains_of(config: &Config) -> Domains {
    Domains { platform: config.platform_domain.clone(), previews: config.previews_domain.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_of_the_state_is_one_pointer() {
        assert_eq!(size_of::<AppState<InMemory>>(), size_of::<usize>());
        assert_eq!(size_of::<AppState<Postgres>>(), size_of::<usize>());
    }
}
