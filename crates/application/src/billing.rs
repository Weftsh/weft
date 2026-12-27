//! The hosted plan (decision 0087): what a team's billing says, whether it may build or add a server, and the link
//! to Stripe's portal. A checkout, the webhook's prompts and the half-minute quantity pass are in
//! `billing_stripe.rs`; every change they make to a team's billing is made under the team's billing lock
//! (`specs/tla/PlanStanding.tla`, `specs/tla/Checkout.tla`). A control plane given no Stripe settings makes none
//! of these, and nothing is charged, asked for or refused for billing.

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use weft_domain::billing::{ServerCap, may_build, monthly, server_cap};
use weft_domain::{
    BranchApp, CloudServer, MonthlyPrice, NeedsPlan, PlanStanding, Project, Revision, RevisionStatus,
    ServerId, ServerRecord, Standing, TeamBilling, TeamId, Timestamp,
};
use weft_domain::{discounted, running};
use weft_ports::{
    ActivityStore, BillingError, BillingProvider, BillingStore, BillingStoreError, Clock, CloudStore,
    DeploymentStore, ProjectStore, ServerStore,
};

use crate::autoscale_reads::PoolRows;
use crate::billing_stripe::Kept;

/// Who a plan's entries in the activity log are from: Stripe said so.
pub const STRIPE: &str = "stripe";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error(transparent)]
    NeedsPlan(#[from] NeedsPlan),
    #[error("Already on a plan: weft billing portal")]
    AlreadyOn,
    #[error("No plan yet: weft billing checkout")]
    NoPlan,
    #[error("Stripe refused: {0}")]
    Refused(String),
    #[error("Stripe could not be reached: {0}")]
    Unreachable(String),
    #[error("billing cannot be read right now: {0}")]
    Unavailable(String),
    /// As many as may already wait to change the team's plan: nothing was changed.
    #[error("too much is changing this team's plan at once: try again in a moment")]
    Busy,
}

impl From<BillingError> for PlanError {
    fn from(error: BillingError) -> Self {
        match error {
            BillingError::NotFound(what) => Self::Refused(format!("Stripe has no {what}")),
            BillingError::NotOurs(what) => Self::Refused(format!("Stripe's {what} is not one Weft made")),
            BillingError::Refused(why) | BillingError::NoCustomer(why) => Self::Refused(why),
            BillingError::Unreachable(why) => Self::Unreachable(why),
        }
    }
}

impl From<BillingStoreError> for PlanError {
    fn from(error: BillingStoreError) -> Self {
        match error {
            BillingStoreError::Busy => Self::Busy,
            BillingStoreError::Unavailable(_) => Self::Unavailable(error.to_string()),
        }
    }
}

/// Any store's error, as billing says it.
pub(crate) fn unavailable(error: impl std::fmt::Display) -> PlanError {
    PlanError::Unavailable(error.to_string())
}

/// Whether each of some teams may add a server, as `Billing::may_add_server` says it of one.
pub(crate) type PlanOfEach = BTreeMap<TeamId, Result<Option<ServerCap>, PlanError>>;

/// How many servers `team` holds or is bringing up, of those listed, connected over SSH and made in a cloud, which may
/// be many teams': connected ones, ones connected over SSH and not installed yet, and ones made in its cloud accounts
/// that have not called in. What a new server is counted against, here and again by the store that keeps it.
fn held(
    team: &TeamId,
    listed: &[ServerRecord],
    connected: &[(TeamId, ServerId)],
    made: &[CloudServer],
) -> u64 {
    let listed = || listed.iter().filter(|server| &server.team == team);
    let retired: BTreeSet<&ServerId> =
        listed().filter(|server| server.standing == Standing::Retired).map(|server| &server.id).collect();
    let connected = connected.iter().filter(|(of, _)| of == team).map(|(_, id)| id);
    let made = made.iter().filter(|server| &server.team == team).map(|server| &server.id);
    let all: BTreeSet<&ServerId> = listed().map(|server| &server.id).chain(connected).chain(made).collect();
    all.difference(&retired).count() as u64
}

/// What `weft billing` says of a team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanShown {
    pub billing: TeamBilling,
    /// The team's connected servers: what the plan's quantity follows.
    pub servers: u64,
    /// What a month costs at that count, after the discounts on the subscription that still run.
    pub monthly: MonthlyPrice,
    /// The discounts on the subscription that still run, as Stripe last said them.
    pub discounts: Vec<weft_domain::Discount>,
    /// Whether a new build goes ahead now, and why not.
    pub may_deploy: Result<(), NeedsPlan>,
    /// What this reading found the plan had moved to, which no event had said.
    pub moved: Option<PlanMoved>,
}

/// One team's plan, or every team's for the quantity pass, over the control plane's stores and Stripe.
#[derive(Debug)]
pub struct Billing<'a, B, P, S, Cl, Pr, D, A, C: ?Sized> {
    pub store: &'a B,
    pub stripe: &'a P,
    pub servers: &'a S,
    pub clouds: &'a Cl,
    pub projects: &'a Pr,
    pub deployments: &'a D,
    pub activity: &'a A,
    pub clock: &'a C,
    /// The operator's price (`WEFT_STRIPE_PRICE`): one item of it on each team's subscription.
    pub price: &'a str,
    /// Where Stripe sends a person back to: the dashboard's Plan tab.
    pub return_url: &'a str,
    /// Where Stripe sends a person who paid: the Plan tab, told to ask at once (a checkout finds a session paid
    /// before its event arrived) rather than wait for the webhook.
    pub paid_url: &'a str,
}

impl<B, P, S, Cl, Pr, D, A, C> Billing<'_, B, P, S, Cl, Pr, D, A, C>
where
    B: BillingStore,
    P: BillingProvider,
    S: ServerStore,
    Cl: CloudStore,
    Pr: ProjectStore,
    D: DeploymentStore,
    A: ActivityStore,
    C: Clock + ?Sized,
{
    /// The team's billing as kept, or a team with nothing at Stripe.
    pub async fn billing(&self, team: &TeamId) -> Result<TeamBilling, PlanError> {
        Ok(self.store.billing(team).await?.unwrap_or_else(|| TeamBilling::new(team.clone())))
    }

    /// The team's connected servers: those whose agents called in and that are not retired (decision 0087).
    pub async fn connected(&self, team: &TeamId) -> Result<u64, PlanError> {
        let servers = self.servers.list(team).await.map_err(unavailable)?;
        Ok(servers.iter().filter(|s| s.standing != Standing::Retired).count() as u64)
    }

    /// The team's apps that are live: each branch, production's or a preview, with a deployment that was built and so is
    /// served. A project that is deleted has none, and a deployment that was removed is served only as production.
    pub(crate) async fn live_apps(&self, team: &TeamId) -> Result<Vec<BranchApp>, PlanError> {
        self.live_apps_of(&self.projects.list(team).await.map_err(unavailable)?).await
    }

    /// Those of `projects` that are live, as `live_apps` counts them.
    pub(crate) async fn live_apps_of(&self, projects: &[Project]) -> Result<Vec<BranchApp>, PlanError> {
        let mut live = Vec::new();
        for project in projects {
            let revisions = self.deployments.revisions(&project.id).await.map_err(unavailable)?;
            let mut serves = None;
            if revisions.iter().any(|r| r.removed.is_some()) {
                let alias = self.deployments.alias(&project.id).await.map_err(unavailable)?;
                serves = alias.current().cloned();
            }
            let live_one = |r: &Revision| r.removed.is_none() || serves.as_ref() == Some(&r.id);
            let ready = revisions.into_iter().filter(|r| r.status == RevisionStatus::Ready);
            for built in ready.filter(live_one) {
                let app = BranchApp { project: built.project, branch: built.branch };
                if !live.contains(&app) {
                    live.push(app);
                }
            }
        }
        Ok(live)
    }

    /// Whether one of the team's apps is live.
    pub async fn first_app_live(&self, team: &TeamId) -> Result<bool, PlanError> {
        Ok(!self.live_apps(team).await?.is_empty())
    }

    /// Whether the team may start a new build: no card until its first app is live (decision 0087). One that may is
    /// judged again before it is built and before it is live (`free_gate.rs`).
    pub async fn may_build(&self, team: &TeamId) -> Result<(), PlanError> {
        let standing = self.billing(team).await?.standing;
        if standing.is_on() {
            return Ok(());
        }
        Ok(may_build(standing, self.first_app_live(team).await?)?)
    }

    /// Whether the team may add one more server, two without a card, and what the store that keeps it holds the team
    /// to: others added since are counted there again, in the step that keeps it.
    pub async fn may_add_server(&self, team: &TeamId) -> Result<Option<ServerCap>, PlanError> {
        let Some(cap) = server_cap(self.billing(team).await?.standing) else { return Ok(None) };
        let listed = self.servers.list(team).await.map_err(unavailable)?;
        let connected = self.servers.connection_ids_of(from_ref(team)).await.map_err(unavailable)?;
        let made = self.clouds.servers(team).await.map_err(unavailable)?;
        cap.one_more(held(team, &listed, &connected, &made))?;
        Ok(Some(cap))
    }

    /// `rows`, and of each of `teams`, those of theirs with a cloud account, whether it may add a server: `may_add_server`
    /// for many teams at once, by the servers `rows` has. Which are connected over SSH is read where a team is under a cap
    /// alone. A plan that does not read back is its own team's failure.
    pub async fn with_plans(&self, mut rows: PoolRows, teams: &[TeamId]) -> Result<PoolRows, PlanError> {
        if teams.is_empty() {
            rows.plans = Some(PlanOfEach::new());
            return Ok(rows);
        }
        let billings = self.store.billings_of(teams).await?;
        let caps: Vec<(TeamId, Result<Option<ServerCap>, PlanError>)> = billings
            .into_iter()
            .map(|(team, billing)| {
                let standing = billing.map(|kept| kept.map_or(PlanStanding::None, |kept| kept.standing));
                (team, standing.map(server_cap).map_err(PlanError::from))
            })
            .collect();
        let under_one = caps.iter().filter(|(_, cap)| matches!(cap, Ok(Some(_))));
        let under_one: Vec<TeamId> = under_one.map(|(team, _)| team.clone()).collect();
        let connected = match under_one.as_slice() {
            [] => Vec::new(),
            some => self.servers.connection_ids_of(some).await.map_err(unavailable)?,
        };
        let judged = |(team, cap): (TeamId, Result<Option<ServerCap>, PlanError>)| {
            let may_add = cap.and_then(|cap| {
                let Some(cap) = cap else { return Ok(None) };
                cap.one_more(held(&team, &rows.records, &connected, &rows.made))?;
                Ok(Some(cap))
            });
            (team, may_add)
        };
        let plans = caps.into_iter().map(judged).collect();
        rows.plans = Some(plans);
        Ok(rows)
    }

    pub async fn show(&self, team: &TeamId) -> Result<PlanShown, PlanError> {
        let Kept { billing, moved } = self.synced(team).await?;
        let servers = self.connected(team).await?;
        let discounts =
            if billing.standing.is_on() { running(&billing.discounts, self.now()) } else { Vec::new() };
        let monthly = discounted(&monthly(servers), &discounts);
        let may_deploy = if billing.standing.is_on() {
            Ok(())
        } else {
            may_build(billing.standing, self.first_app_live(team).await?)
        };
        Ok(PlanShown { billing, servers, monthly, discounts, may_deploy, moved })
    }

    /// The team's plan as Stripe says it now, kept whole while it is on, so a coupon applied or removed at Stripe, or
    /// a plan ended there with its event lost, shows without waiting for a webhook. When Stripe cannot be asked, or too
    /// much is changing the plan already, what was kept stands.
    async fn synced(&self, team: &TeamId) -> Result<Kept, PlanError> {
        let billing = self.billing(team).await?;
        if !billing.standing.is_on() {
            return Ok(Kept { billing, moved: None });
        }
        let lock = match self.store.lock_billing(team).await {
            Err(BillingStoreError::Busy) => return Ok(Kept { billing, moved: None }),
            lock => lock?,
        };
        let synced = self.synced_held(&lock, team).await;
        self.store.unlock_billing(lock).await;
        match synced {
            // The store itself failed: say so, as every read of billing does.
            Err(error @ PlanError::Unavailable(_)) => Err(error),
            // Stripe could not be asked: what was kept stands.
            Err(_) => Ok(Kept { billing, moved: None }),
            Ok(kept) => Ok(kept),
        }
    }

    async fn synced_held(&self, lock: &B::BillingLock, team: &TeamId) -> Result<Kept, PlanError> {
        let billing = self.billing(team).await?;
        if !billing.standing.is_on() {
            return Ok(Kept { billing, moved: None });
        }
        self.reread(lock, billing).await
    }

    /// A link to Stripe's customer portal for the team, where a person changes the card, reads invoices and
    /// cancels.
    pub async fn portal(&self, team: &TeamId) -> Result<String, PlanError> {
        let billing = self.billing(team).await?;
        let Some(customer) = billing.customer.filter(|_| billing.subscription.is_some()) else {
            return Err(PlanError::NoPlan);
        };
        Ok(self.stripe.portal(&customer, self.return_url).await?)
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.clock.now()
    }
}

impl PoolRows {
    /// Whether `team`, which has a cloud account, may add a server, as `Autoscaling::plan` has it; `told` where no plan was
    /// read, as on a control plane that does not bill. Fails where the team's could not be read, or was not as it had no
    /// account yet: it may be held to fewer servers than it has.
    pub(crate) fn plan(
        &self,
        team: &TeamId,
        told: Result<Option<ServerCap>, NeedsPlan>,
    ) -> Result<Result<Option<ServerCap>, NeedsPlan>, PlanError> {
        let Some(plans) = &self.plans else { return Ok(told) };
        match plans.get(team) {
            Some(Err(PlanError::NeedsPlan(why))) => Ok(Err(*why)),
            Some(plan) => plan.clone().map(Ok),
            None => Err(PlanError::Unavailable("the team had no cloud account yet".to_owned())),
        }
    }
}

/// What a plan moved to, for the activity log and analytics: on, lapsed, or its card declined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanMoved {
    Started,
    Lapsed,
    Declined,
}

impl PlanMoved {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Lapsed => "lapsed",
            Self::Declined => "had a payment declined",
        }
    }

    /// What moved, from `before` to `after`, if anything a person is told of.
    pub const fn between(before: PlanStanding, after: PlanStanding) -> Option<Self> {
        match (before.is_on(), after) {
            (false, PlanStanding::Active | PlanStanding::PastDue) => Some(Self::Started),
            (true, PlanStanding::Lapsed) => Some(Self::Lapsed),
            (true, PlanStanding::PastDue) if !matches!(before, PlanStanding::PastDue) => Some(Self::Declined),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "billing_tests.rs"]
mod tests;
