//! What every request handler shares: the ports, wired once at start.

use std::sync::Arc;

use weft_adapter_crypto::RandomTokens;
use weft_adapter_fakes::{
    MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs, MemoryLogs, MemoryProjects,
    MemoryServers,
};
use weft_adapter_postgres::PgStores;
use weft_application::{
    BuildPolicy, Builds, Bypass, Deployments, Domains as CustomDomains, EnvVars, Logs, Projects, Servers,
};
use weft_contracts::Domains;
use weft_domain::TeamId;
use weft_ports::{
    BypassStore, Clock, DeploymentStore, DomainStore, EnvStore, Ids, JobQueue, LogStore, MessageAuth,
    ProjectStore, Sealer, ServerStore, Tokens,
};

use crate::config::Config;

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
}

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
    /// Issues bypass tokens and digests them: SHA-256 everywhere, since routers check the same digests.
    pub tokens: Arc<dyn Tokens>,
    /// Seals variable values before they are stored, and opens them for `env pull` and builds.
    pub sealer: Arc<dyn Sealer>,
    /// Checks GitHub's webhook signatures; `None` turns the webhook off.
    pub github_webhook: Option<Arc<dyn MessageAuth>>,
    pub ids: Arc<dyn Ids>,
    pub clock: Arc<dyn Clock>,
    pub domains: Domains,
    pub token: String,
    /// The token agents present; `None` turns the agent API off.
    pub agent_token: Option<String>,
    pub build_policy: BuildPolicy,
    /// One team until GitHub sign-in lands: everyone with the token acts for it.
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
        let (projects, deployments, jobs, servers, env, logs, custom_domains, bypass_tokens) = stores;
        Self {
            projects: Arc::new(projects),
            deployments: Arc::new(deployments),
            jobs: Arc::new(jobs),
            servers: Arc::new(servers),
            env: Arc::new(env),
            logs: Arc::new(logs),
            custom_domains: Arc::new(custom_domains),
            bypass_tokens: Arc::new(bypass_tokens),
            tokens: Arc::new(RandomTokens),
            sealer: Arc::new(sealer),
            github_webhook: None,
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

    pub fn servers(&self) -> Servers<'_, S::Servers, dyn Clock> {
        Servers { store: &self.servers, clock: &*self.clock }
    }

    pub fn builds(&self) -> Builds<'_, S::Jobs, S::Deployments, dyn Ids, dyn Clock> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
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
            tokens: Arc::clone(&self.tokens),
            sealer: Arc::clone(&self.sealer),
            github_webhook: self.github_webhook.clone(),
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
