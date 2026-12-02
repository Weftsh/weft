//! What every request handler shares: the ports, wired once at start.

use std::sync::Arc;

use weft_adapter_crypto::{Ed25519Signer, Ed25519SshKeys, RandomTokens};
use weft_adapter_fakes::{
    MemoryAccounts, MemoryBypass, MemoryClouds, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs,
    MemoryLogs, MemoryProjects, MemoryServers,
};
use weft_adapter_postgres::PgStores;
use weft_adapter_ssh::SshShell;
use weft_application::{
    Accounts, Autoscaling, BuildPolicy, Builds, Bypass, Clouds, Connect, Deployments,
    Domains as CustomDomains, EnvVars, Install, Logs, Projects, Servers,
};
use weft_contracts::Domains;
use weft_domain::{CloudKind, TeamId};
use weft_ports::{
    AccountStore, ActivityStore, BypassStore, Clock, CloudStore, ComputeProvider, DeploymentStore,
    DomainStore, EnvStore, GitHubSignIn, Ids, Importer, JobQueue, LogStore, MessageAuth, ProjectStore,
    RemoteShell, Sealer, ServerStore, Signer, SshKeys, Tokens,
};

use crate::cloud::Cloud;
use crate::config::Config;
use crate::github::SignInWithGitHub;
use crate::importer::ImportFrom;
use crate::shell::Shell;

/// The branch whose ready builds go live. One per project, configurable once projects carry settings.
pub const PRODUCTION_BRANCH: &str = "main";

/// Which store implements each port: Postgres when the control plane is given one, memory otherwise.
pub trait Stores: Send + Sync + 'static {
    type Projects: ProjectStore + 'static;
    type Deployments: DeploymentStore + 'static;
    type Jobs: JobQueue + 'static;
    type Servers: ServerStore + 'static;
    type Env: EnvStore + 'static;
    type Logs: LogStore + 'static;
    type Domains: DomainStore + 'static;
    type Bypass: BypassStore + 'static;
    type Accounts: AccountStore + 'static;
    type Clouds: CloudStore + 'static;
    type Activity: ActivityStore + 'static;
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
}

/// The autoscaler over this control plane's stores.
pub type AutoscalingOf<'a, S> = Autoscaling<
    'a,
    <S as Stores>::Servers,
    <S as Stores>::Clouds,
    <S as Stores>::Jobs,
    <S as Stores>::Activity,
    dyn Sealer,
    dyn Ids,
    dyn Clock,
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
);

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
    /// Signs the grants that open previews; routers get its public key (decision 0014).
    pub signer: Arc<dyn Signer>,
    /// Reads projects from Vercel to move them here (decision 0015); `None` turns importing off.
    pub importer: Option<Arc<dyn ImportFrom>>,
    /// Makes each connected server a key of its own (decision 0016).
    pub ssh_keys: Arc<dyn SshKeys>,
    /// Runs commands on connected servers over SSH, to install Weft on them.
    pub shell: Shell,
    /// Where servers download the agent and router, and which release.
    pub releases_url: String,
    pub release_version: String,
    /// How long a preview may sit idle before its server freezes it, in seconds; `None` keeps previews on.
    pub freeze_previews_after: Option<u64>,
    /// Where browsers reach this control plane, without a trailing slash.
    pub public_url: String,
    pub ids: Arc<dyn Ids>,
    pub clock: Arc<dyn Clock>,
    pub domains: Domains,
    pub token: String,
    /// The token agents present; `None` turns the agent API off.
    pub agent_token: Option<String>,
    pub build_policy: BuildPolicy,
    /// One team: the operator's token and every member act for it (decision 0013).
    pub team: TeamId,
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
            providers: crate::cloud::real(),
            tokens: Arc::new(RandomTokens),
            sealer: Arc::new(sealer),
            github_webhook: None,
            github: None,
            signer: Arc::new(Ed25519Signer::ephemeral()),
            importer: None,
            ssh_keys: Arc::new(Ed25519SshKeys),
            shell: Shell(Arc::new(SshShell)),
            releases_url: config.releases_url.clone(),
            release_version: config.release_version.clone(),
            freeze_previews_after: config.freeze_previews_after,
            public_url: config.public_url.clone(),
            ids: Arc::new(ids),
            clock: Arc::new(clock),
            domains: Domains {
                platform: config.platform_domain.clone(),
                previews: config.previews_domain.clone(),
            },
            token: config.token.clone(),
            agent_token: config.agent_token.clone(),
            build_policy: BuildPolicy::default(),
            team: TeamId::first(),
        }
    }

    /// Turns on GitHub's webhook, checking deliveries with `auth` (the webhook secret).
    #[must_use]
    pub fn with_github_webhook(mut self, auth: impl MessageAuth + 'static) -> Self {
        self.github_webhook = Some(Arc::new(auth));
        self
    }

    /// Turns on signing in with GitHub, through `github`.
    #[must_use]
    pub fn with_github(mut self, github: impl GitHubSignIn + 'static) -> Self {
        self.github = Some(Arc::new(github));
        self
    }

    /// Signs preview grants with `signer` instead of a key that lives as long as this process.
    #[must_use]
    pub fn with_signer(mut self, signer: impl Signer + 'static) -> Self {
        self.signer = Arc::new(signer);
        self
    }

    /// Imports projects from another host through `importer`.
    #[must_use]
    pub fn with_importer(mut self, importer: impl Importer + 'static) -> Self {
        self.importer = Some(Arc::new(importer));
        self
    }

    /// Reaches servers over SSH through `shell` instead of SSH itself.
    #[must_use]
    pub fn with_shell(mut self, shell: impl RemoteShell + 'static) -> Self {
        self.shell = Shell(Arc::new(shell));
        self
    }

    /// Creates `kind`'s servers with `provider` instead of the real cloud.
    #[must_use]
    pub fn with_cloud(mut self, kind: CloudKind, provider: impl ComputeProvider + 'static) -> Self {
        self.providers.retain(|(k, _)| *k != kind);
        self.providers.push((kind, Cloud::new(provider)));
        self
    }

    /// The provider for `kind`.
    pub(crate) fn provider(&self, kind: CloudKind) -> Option<&Cloud> {
        self.providers.iter().find(|(k, _)| *k == kind).map(|(_, p)| p)
    }

    pub fn clouds(&self) -> Clouds<'_, S::Clouds, dyn Sealer, dyn Ids, dyn Clock> {
        Clouds { store: &self.clouds, sealer: &*self.sealer, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn accounts(&self) -> Accounts<'_, S::Accounts, dyn Tokens, dyn Clock, dyn Ids> {
        Accounts { store: &self.accounts, tokens: &*self.tokens, clock: &*self.clock, ids: &*self.ids }
    }

    pub fn projects(&self) -> Projects<'_, S::Projects, dyn Ids, dyn Clock> {
        Projects { store: &self.projects, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn deployments(&self) -> Deployments<'_, S::Deployments, dyn Ids, dyn Clock> {
        Deployments { store: &self.deployments, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn env_vars(&self) -> EnvVars<'_, S::Env, dyn Sealer, dyn Clock> {
        EnvVars { store: &self.env, sealer: &*self.sealer, clock: &*self.clock }
    }

    /// Custom domains; the platform's and the previews' domains are never a project's to claim.
    pub fn custom_domains(&self) -> CustomDomains<'_, S::Domains, S::Projects> {
        CustomDomains {
            domains: &self.custom_domains,
            projects: &self.projects,
            team: &self.team,
            platform_domains: [&self.domains.platform, &self.domains.previews],
        }
    }

    pub fn bypass(&self) -> Bypass<'_, S::Bypass, dyn Tokens, dyn Ids, dyn Clock> {
        Bypass { store: &self.bypass_tokens, tokens: &*self.tokens, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn logs(&self) -> Logs<'_, S::Logs> {
        Logs { store: &self.logs }
    }

    pub fn connect(&self) -> Connect<'_, S::Servers, dyn SshKeys, dyn Sealer, dyn Ids, dyn Clock> {
        Connect {
            store: &self.servers,
            keys: &*self.ssh_keys,
            sealer: &*self.sealer,
            ids: &*self.ids,
            clock: &*self.clock,
        }
    }

    pub fn install(&self) -> Install<'_, S::Servers, dyn Sealer, Shell> {
        Install { store: &self.servers, sealer: &*self.sealer, shell: &self.shell }
    }

    pub fn servers(&self) -> Servers<'_, S::Servers, dyn Clock> {
        Servers { store: &self.servers, clock: &*self.clock }
    }

    pub fn autoscaling(&self) -> AutoscalingOf<'_, S> {
        Autoscaling {
            servers: &self.servers,
            clouds: &self.clouds,
            jobs: &self.jobs,
            activity: &self.activity,
            sealer: &*self.sealer,
            ids: &*self.ids,
            clock: &*self.clock,
            policy: weft_domain::ScalingPolicy::default(),
            production_branch: PRODUCTION_BRANCH,
        }
    }

    pub fn builds(&self) -> Builds<'_, S::Jobs, S::Deployments, S::Servers, dyn Ids, dyn Clock> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &*self.ids,
            clock: &*self.clock,
            policy: self.build_policy,
            production_branch: PRODUCTION_BRANCH,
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
            providers: self.providers.clone(),
            tokens: Arc::clone(&self.tokens),
            sealer: Arc::clone(&self.sealer),
            github_webhook: self.github_webhook.clone(),
            github: self.github.clone(),
            signer: Arc::clone(&self.signer),
            importer: self.importer.clone(),
            ssh_keys: Arc::clone(&self.ssh_keys),
            shell: self.shell.clone(),
            releases_url: self.releases_url.clone(),
            release_version: self.release_version.clone(),
            freeze_previews_after: self.freeze_previews_after,
            public_url: self.public_url.clone(),
            ids: Arc::clone(&self.ids),
            clock: Arc::clone(&self.clock),
            domains: self.domains.clone(),
            token: self.token.clone(),
            agent_token: self.agent_token.clone(),
            build_policy: self.build_policy,
            team: self.team.clone(),
        }
    }
}

impl<S: Stores> std::fmt::Debug for AppState<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("domains", &self.domains)
            .field("team", &self.team)
            .finish_non_exhaustive()
    }
}
