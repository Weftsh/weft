//! The use cases over the state's stores and ports, each borrowing what it needs for one request.

use std::sync::atomic::Ordering;

use weft_application::{
    Accounts, AgentUpdates, Allowances, Audited, Autoscaling, Builds, BuildsKept, Bypass, Clouds, Connect,
    Deployments, DomainRecords, Domains as CustomDomains, EnvVars, Idempotency, InBucket, Install,
    KeptBuilds, KeysGivenUp, Logs, ProductionKeys, Projects, ReferralRewards, Referrals, Removal, Servers,
    ShareLinks, SshKey,
};
use weft_domain::{CloudKind, OurDomains, TeamId};
use weft_ports::{Clock, Ids, MessageAuth, Sealer, SshKeys, Tokens};

use crate::billing::BillingOf;
use crate::cloud::Cloud;
use crate::loop_places::AtTheDatabase;
use crate::shell::Shell;
use crate::state::{AbuseOf, AppState, AutoscalingOf, MovingOf, Stores};

/// The SSH sessions one request opens on one of a team's servers, each in the team's audit trail under who asked
/// (decision 0016). The use cases that reach a server over SSH take nothing else, so no session goes unwritten.
pub(crate) type Ssh<'a, S> = Audited<'a, Shell, <S as Stores>::Activity, dyn Clock>;

/// Builds, each deploy among them judged again by its team's plan where this control plane bills (decision 0087).
pub(crate) type BuildsOf<'a, S> = Builds<
    'a,
    <S as Stores>::Jobs,
    <S as Stores>::Deployments,
    <S as Stores>::Servers,
    dyn Ids,
    dyn Clock,
    Option<BillingOf<'a, S>>,
>;

/// The team's marketplace services, with every store they touch.
pub(crate) type MarketplaceOf<'a, S> = weft_application::TeamMarketplace<
    'a,
    <S as Stores>::Marketplace,
    <S as Stores>::Projects,
    <S as Stores>::Env,
    <S as Stores>::Servers,
    <S as Stores>::Storage,
>;

/// A project's custom domains, with what proves one another team holds (decision 0182).
pub(crate) type CustomDomainsOf<'a, S> = CustomDomains<
    'a,
    <S as Stores>::Domains,
    <S as Stores>::Projects,
    crate::domain_checks::HeldResolver,
    <S as Stores>::Activity,
    dyn MessageAuth,
    dyn Clock,
>;

/// Awards a pending referral when Stripe reports a paid invoice (decision 0197).
pub(crate) type ReferralRewardsOf<'a, S> =
    ReferralRewards<'a, <S as Stores>::Referrals, <S as Stores>::Billing, crate::billing::Stripe, dyn Clock>;

impl<S: Stores> AppState<S> {
    /// Whether this control plane offers its servers the previews wildcard (decision 0101): only once it publishes
    /// names, closed to sign-up, and with the operator's leave.
    pub(crate) fn wildcard(&self) -> weft_application::Wildcard {
        weft_application::Wildcard {
            publishes: self.names_published.load(Ordering::Relaxed),
            open_sign_up: self.open_sign_up,
            turned_off: !self.preview_wildcard,
        }
    }

    /// The DNS-01 values servers ask to have published, as their agents ask.
    pub(crate) fn challenges(&self) -> weft_application::ChallengeRequests<'_, S::Servers> {
        weft_application::ChallengeRequests {
            store: &self.servers,
            wildcard: self.wildcard(),
            previews: &self.domains.previews,
        }
    }

    /// The provider for `kind`.
    pub(crate) fn provider(&self, kind: CloudKind) -> Option<&Cloud> {
        self.vendors.clouds.iter().find(|(k, _)| *k == kind).map(|(_, p)| p)
    }

    /// `team`'s cloud accounts and the servers Weft made in them (decision 0041).
    pub fn clouds<'a>(&'a self, team: &'a TeamId) -> Clouds<'a, S::Clouds, dyn Sealer, dyn Ids, dyn Clock> {
        Clouds { team, store: &self.clouds, sealer: &*self.sealer, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn accounts(&self) -> Accounts<'_, S::Accounts, dyn Tokens, dyn Clock, dyn Ids> {
        Accounts {
            store: &self.accounts,
            tokens: &*self.tokens,
            clock: &*self.clock,
            ids: &*self.ids,
            open_sign_up: self.open_sign_up,
            min_account_days: self.abuse.min_account_days,
        }
    }

    /// Each team's daily allowance of projects and servers, as the operator set it (decision 0088).
    pub fn allowances(&self) -> Allowances<'_, S::Allowances, dyn Clock, dyn Ids> {
        Allowances {
            store: &self.allowances,
            clock: &*self.clock,
            ids: &*self.ids,
            per_day: self.abuse.per_day,
        }
    }

    /// Reports of abuse and takedowns (decision 0089).
    pub fn abuse_reports(&self) -> AbuseOf<'_, S> {
        weft_application::Abuse {
            store: &self.reports,
            projects: &self.projects,
            domains: &self.custom_domains,
            activity: &self.activity,
            clock: &*self.clock,
            ids: &*self.ids,
            ours: OurDomains { platform: &self.domains.platform, previews: &self.domains.previews },
        }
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
    pub fn domain_records(&self) -> DomainRecords<'_, S::Deployments, S::Servers> {
        DomainRecords {
            deployments: &self.deployments,
            servers: &self.servers,
            platform_domain: &self.domains.platform,
            published: self.names_published.load(Ordering::Relaxed),
        }
    }

    /// A project's custom domains; one another team holds moves here once DNS holds this team's proof
    /// (decision 0182), read by the resolver the domain checks ask.
    pub fn custom_domains(&self) -> CustomDomainsOf<'_, S> {
        CustomDomains {
            domains: &self.custom_domains,
            projects: &self.projects,
            platform_domains: [&self.domains.platform, &self.domains.previews],
            resolver: self.domain_checks.as_ref().map(crate::domain_checks::DomainChecking::resolver),
            proofs: &*self.macs.domain_proofs,
            activity: &*self.activity,
            clock: &*self.clock,
        }
    }

    /// The team's private networks (decision 0167).
    pub fn networks(&self) -> weft_application::Networks<'_, S::Networks, S::Projects> {
        weft_application::Networks { networks: &self.networks, projects: &self.projects }
    }

    /// Marketplace services (decision 0214).
    pub fn marketplace(&self) -> MarketplaceOf<'_, S> {
        weft_application::Marketplace {
            services: &self.marketplace,
            projects: &self.projects,
            env: &self.env,
            servers: &self.servers,
            storage: &self.storage,
            sealer: &*self.sealer,
            clock: &*self.clock,
            ids: &*self.ids,
            tokens: &*self.tokens,
        }
    }

    pub fn bypass(&self) -> Bypass<'_, S::Bypass, dyn Tokens, dyn Ids, dyn Clock> {
        Bypass { store: &self.bypass_tokens, tokens: &*self.tokens, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn share_links(&self) -> ShareLinks<'_, S::ShareLinks, dyn Ids, dyn Clock> {
        ShareLinks { store: &self.share_links, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn production_keys(&self) -> ProductionKeys<'_, S::AppKeys, dyn Clock> {
        ProductionKeys { store: &self.production_keys, clock: &*self.clock }
    }

    /// Personal referral codes and attributed signups (decision 0197).
    pub fn referrals(&self) -> Referrals<'_, S::Referrals, dyn Tokens, dyn Ids, dyn Clock> {
        Referrals { store: &self.referrals, tokens: &*self.tokens, ids: &*self.ids, clock: &*self.clock }
    }

    /// Awards a pending referral when a Stripe invoice is paid (decision 0197).
    pub fn referral_rewards(&self) -> Option<ReferralRewardsOf<'_, S>> {
        let stripe = self.stripe.as_ref()?;
        Some(ReferralRewards {
            referrals: &self.referrals,
            billing: &self.billing,
            stripe: &stripe.stripe,
            clock: &*self.clock,
        })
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

    /// SSH to `team`'s server `server`, asked for by `by` while `asked` (`installing Weft`).
    pub fn ssh<'a>(&'a self, team: &'a TeamId, server: &'a str, by: &'a str, asked: &'a str) -> Ssh<'a, S> {
        Audited {
            shell: &self.shell,
            activity: &*self.activity,
            clock: &*self.clock,
            team,
            server,
            by,
            asked,
        }
    }

    pub fn install<'a>(
        &'a self,
        ssh: &'a Ssh<'a, S>,
    ) -> Install<'a, S::Servers, S::Servers, dyn Sealer, Ssh<'a, S>, dyn Clock> {
        Install {
            store: &self.servers,
            installs: &self.servers,
            sealer: &*self.sealer,
            shell: ssh,
            clock: &*self.clock,
        }
    }

    pub fn ssh_key<'a>(
        &'a self,
        ssh: &'a Ssh<'a, S>,
    ) -> SshKey<'a, S::Servers, dyn SshKeys, dyn Sealer, Ssh<'a, S>, impl Fn() -> u64 + Send + Sync + 'a>
    {
        SshKey {
            store: &self.servers,
            keys: &*self.ssh_keys,
            sealer: &*self.sealer,
            shell: ssh,
            stamp: || crate::install_stamp::install_stamp(self.clock.now()),
        }
    }

    /// Weft's own keys given up by themselves (decision 0251), each SSH session of that in its team's audit trail.
    pub fn keys_given_up(&self) -> KeysGivenUp<'_, S::Servers, dyn Sealer, Shell, S::Activity, dyn Clock> {
        KeysGivenUp {
            installs: &self.servers,
            sealer: &*self.sealer,
            shell: &self.shell,
            activity: &*self.activity,
            clock: &*self.clock,
        }
    }

    pub fn removal<'a>(&'a self, ssh: &'a Ssh<'a, S>) -> Removal<'a, S::Servers, dyn Sealer, Ssh<'a, S>> {
        Removal { store: &self.servers, sealer: &*self.sealer, shell: ssh }
    }

    pub fn idempotency(&self) -> Idempotency<'_, S::Idempotency, dyn Sealer, dyn Clock, dyn MessageAuth> {
        Idempotency {
            store: &self.idempotency,
            sealer: &*self.sealer,
            clock: &*self.clock,
            fingerprints: &*self.macs.fingerprints,
        }
    }

    pub fn servers(&self) -> Servers<'_, S::Servers, dyn Clock> {
        Servers { store: &self.servers, clock: &*self.clock }
    }

    /// Each server's agent moved to `WEFT_RELEASE_VERSION` in stages (decision 0069).
    pub fn agent_updates(
        &self,
    ) -> AgentUpdates<'_, S::Rollouts, S::Activity, S::Projects, S::Servers, dyn Clock> {
        AgentUpdates {
            rollouts: &self.rollouts,
            activity: &self.activity,
            projects: &self.projects,
            servers: &self.servers,
            clock: &*self.clock,
            release: &self.release_version,
            listening: &self.changes.heard_since,
        }
    }

    /// `team`'s pool (decision 0041).
    pub fn autoscaling<'a>(&'a self, team: &'a TeamId) -> AutoscalingOf<'a, S> {
        Autoscaling {
            team,
            servers: &self.servers,
            clouds: &self.clouds,
            jobs: &self.jobs,
            activity: &self.activity,
            projects: &self.projects,
            domains: &self.custom_domains,
            metrics: &self.metrics,
            deployments: &self.deployments,
            bucket: None,
            kept: &InBucket::Unknown,
            published: self.names_published.load(Ordering::Relaxed),
            sealer: &*self.sealer,
            ids: &*self.ids,
            clock: &*self.clock,
            policy: weft_domain::ScalingPolicy::default(),
            plan: Ok(None),
            stranded: &[],
            still_short: &[],
            turns: &AtTheDatabase,
        }
    }

    /// Whether `team` has a bucket; `None` when that cannot be read now, which is not "none". No move is booked by it: that
    /// asks the bucket (`kept_builds`).
    pub async fn has_bucket(&self, team: &TeamId) -> Option<bool> {
        match self.storage(team).connection().await {
            Ok(connected) => Some(connected.is_some()),
            Err(error) => {
                tracing::warn!(%team, %error, "whether a team has a bucket cannot be read now");
                None
            }
        }
    }

    /// Where a team's builds are kept, which every move asks before it is booked: in `bucket`, its `kept_builds`.
    pub fn builds_kept<'a>(&'a self, bucket: &'a dyn KeptBuilds) -> BuildsKept<'a, S::Deployments> {
        BuildsKept { deployments: &self.deployments, bucket }
    }

    /// Apps moving between `team`'s servers (decision 0071).
    pub fn moving<'a>(&'a self, team: &'a TeamId) -> MovingOf<'a, S> {
        weft_application::Moving {
            team,
            servers: &self.servers,
            projects: &self.projects,
            activity: &self.activity,
            domains: &self.custom_domains,
            published: self.names_published.load(Ordering::Relaxed),
            ids: &*self.ids,
            clock: &*self.clock,
        }
    }

    pub fn builds(&self) -> BuildsOf<'_, S> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &*self.ids,
            clock: &*self.clock,
            policy: self.build_policy,
            gate: self.plan(),
        }
    }

    /// Folders uploaded to deploy (decision 0096).
    pub fn uploads(&self) -> weft_application::Uploads<'_, S::Uploads, dyn Ids, dyn Clock> {
        weft_application::Uploads { store: &self.uploads, ids: &*self.ids, clock: &*self.clock }
    }
}
