//! The hosted plan (decision 0087): what a team's billing says, whether it may build or add a server, and the link
//! to Stripe's portal. A checkout, the webhook's prompts and the half-minute quantity pass are in
//! `billing_stripe.rs`; every change they make to a team's billing is made under the team's billing lock
//! (`specs/tla/PlanStanding.tla`, `specs/tla/Checkout.tla`). A control plane given no Stripe settings makes none
//! of these, and nothing is charged, asked for or refused for billing.

use std::collections::BTreeSet;

use weft_domain::billing::{may_add_server, may_build, monthly};
use weft_domain::{
    MonthlyPrice, NeedsPlan, PlanStanding, RevisionStatus, Standing, TeamBilling, TeamId, Timestamp,
};
use weft_ports::{
    ActivityStore, BillingError, BillingProvider, BillingStore, BillingStoreError, Clock, CloudStore,
    DeploymentStore, ProjectStore, ServerStore,
};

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
}

impl From<BillingError> for PlanError {
    fn from(error: BillingError) -> Self {
        match error {
            BillingError::NotFound(what) => Self::Refused(format!("Stripe has no {what}")),
            BillingError::Refused(why) => Self::Refused(why),
            BillingError::Unreachable(why) => Self::Unreachable(why),
        }
    }
}

impl From<BillingStoreError> for PlanError {
    fn from(error: BillingStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// Any store's error, as billing says it.
pub(crate) fn unavailable(error: impl std::fmt::Display) -> PlanError {
    PlanError::Unavailable(error.to_string())
}

/// What `weft billing` says of a team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanShown {
    pub billing: TeamBilling,
    /// The team's connected servers: what the plan's quantity follows.
    pub servers: u64,
    /// What a month costs at that count.
    pub monthly: MonthlyPrice,
    /// Whether a new build goes ahead now, and why not.
    pub may_deploy: Result<(), NeedsPlan>,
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

    /// The servers the team holds or is bringing up: connected ones, ones connected over SSH and not installed
    /// yet, and ones made in its cloud accounts that have not called in. What a new server is counted against.
    async fn holding(&self, team: &TeamId) -> Result<u64, PlanError> {
        let listed = self.servers.list(team).await.map_err(unavailable)?;
        let retired: BTreeSet<String> =
            listed.iter().filter(|s| s.standing == Standing::Retired).map(|s| s.id.to_string()).collect();
        let mut held: BTreeSet<String> =
            listed.iter().filter(|s| s.standing != Standing::Retired).map(|s| s.id.to_string()).collect();
        let connections = self.servers.connections(team).await.map_err(unavailable)?;
        held.extend(connections.into_iter().map(|c| c.id.to_string()));
        let made = self.clouds.servers(team).await.map_err(unavailable)?;
        held.extend(made.into_iter().map(|m| m.id.to_string()));
        Ok(held.difference(&retired).count() as u64)
    }

    /// Whether one of the team's deployments, production's or a preview, was built and so is served.
    pub async fn first_app_live(&self, team: &TeamId) -> Result<bool, PlanError> {
        for project in self.projects.list(team).await.map_err(unavailable)? {
            let revisions = self.deployments.revisions(&project.id).await.map_err(unavailable)?;
            if revisions.iter().any(|r| r.status == RevisionStatus::Ready) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the team may start a new build: no card until its first app is live (decision 0087).
    pub async fn may_build(&self, team: &TeamId) -> Result<(), PlanError> {
        let standing = self.billing(team).await?.standing;
        if standing.is_on() {
            return Ok(());
        }
        Ok(may_build(standing, self.first_app_live(team).await?)?)
    }

    /// Whether the team may add one more server: two without a card.
    pub async fn may_add_server(&self, team: &TeamId) -> Result<(), PlanError> {
        let standing = self.billing(team).await?.standing;
        if standing.is_on() {
            return Ok(());
        }
        Ok(may_add_server(standing, self.holding(team).await?)?)
    }

    pub async fn show(&self, team: &TeamId) -> Result<PlanShown, PlanError> {
        let billing = self.billing(team).await?;
        let servers = self.connected(team).await?;
        let may_deploy = if billing.standing.is_on() {
            Ok(())
        } else {
            may_build(billing.standing, self.first_app_live(team).await?)
        };
        Ok(PlanShown { billing, servers, monthly: monthly(servers), may_deploy })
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

/// What a plan moved to, for the activity log and analytics: on, lapsed, or its card declined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanMoved {
    Started,
    Lapsed,
    Declined,
}

impl PlanMoved {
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
