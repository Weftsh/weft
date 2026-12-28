//! The half-minute pass over every plan that is on (decision 0087): its quantity brought to the team's servers, and the
//! plan itself read from Stripe again once it is past the end of its period. Stripe sends an event as a plan is renewed
//! or ends, and one may never arrive: Weft's word alone would keep an ended plan on for good
//! (`specs/tla/PlanStanding.tla`, `must-fail-lost`).

use std::collections::BTreeMap;
use std::time::Duration;

use weft_domain::billing::quantity;
use weft_domain::{Standing, TeamBilling, TeamId, Timestamp};
use weft_ports::{
    ActivityStore, BillingError, BillingProvider, Clock, CloudStore, DeploymentStore, ProjectStore,
    ServerStore, TellsOfBilling,
};

use crate::billing::{Billing, PlanError, PlanMoved, unavailable};

/// How long after the pass read a plan again it may read it once more.
const AGAIN_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// The most plans one pass reads again, each under its team's lock while Stripe answers.
const MOST_A_PASS: usize = 10;

/// What a pass did for a team: the quantity it set, and what it found the plan had moved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Passed {
    pub quantity: Option<u64>,
    pub moved: Option<PlanMoved>,
}

/// When the pass last read each team's plan again, kept from one pass to the next while the process runs.
#[derive(Debug, Default)]
pub struct Rereads(BTreeMap<TeamId, Timestamp>);

impl Rereads {
    /// Whether to read `billing`'s plan again at `now`: past the end of its period with no word of the next, or with
    /// no period Weft knows of, and not read again for a day. Asked to, it counts as read, whatever Stripe answers.
    fn due(&mut self, billing: &TeamBilling, now: Timestamp) -> bool {
        let over = billing.period_end.is_none_or(|end| end <= now);
        let lately = self.0.get(&billing.team).is_some_and(|at| now.since(*at) < AGAIN_AFTER);
        let due = over && !lately;
        if due {
            self.0.insert(billing.team.clone(), now);
        }
        due
    }
}

impl<B, P, S, Cl, Pr, D, A, C> Billing<'_, B, P, S, Cl, Pr, D, A, C>
where
    B: TellsOfBilling<A>,
    P: BillingProvider,
    S: ServerStore,
    Cl: CloudStore,
    Pr: ProjectStore,
    D: DeploymentStore,
    A: ActivityStore,
    C: Clock + ?Sized,
{
    /// Every team whose plan is on, with its quantity brought to its connected servers under its lock, Stripe
    /// prorating the change, and its plan read again when `reads` says to: what was done, or why not, team by team.
    /// The servers of all of them are read once, to see whose count is not its quantity: when that read fails, the
    /// whole pass is left to the next one. After it, a team that cannot be looked after ends no other's.
    pub async fn pass(
        &self,
        reads: &mut Rereads,
    ) -> Result<Vec<(TeamId, Result<Passed, PlanError>)>, PlanError> {
        let (mut done, mut read) = (Vec::new(), 0);
        let on: Vec<_> = self.store.billings().await?.into_iter().filter(|b| b.standing.is_on()).collect();
        // Before any plan counts as read again, which a pass that ends here did not do.
        let connected = self.connected_of(&on).await?;
        for billing in on {
            let again = read < MOST_A_PASS && reads.due(&billing, self.now());
            read += usize::from(again);
            let counted = connected.get(&billing.team).copied().unwrap_or_default();
            let answer = self.follow(&billing, counted, again).await;
            if answer != Ok(Passed::default()) {
                done.push((billing.team, answer));
            }
        }
        Ok(done)
    }

    /// What `connected` counts for each team of `plans`, in one read. A team with none is not in it.
    async fn connected_of(&self, plans: &[TeamBilling]) -> Result<BTreeMap<TeamId, u64>, PlanError> {
        let mut counts = BTreeMap::new();
        if plans.is_empty() {
            return Ok(counts);
        }
        let teams: Vec<TeamId> = plans.iter().map(|billing| billing.team.clone()).collect();
        let servers = self.servers.list_of(&teams).await.map_err(unavailable)?;
        for server in servers.into_iter().filter(|s| s.standing != Standing::Retired) {
            *counts.entry(server.team).or_default() += 1;
        }
        Ok(counts)
    }

    /// The quantity of `billing`'s team, set under its lock when it is not that of the servers `counted` by the pass, and
    /// its plan read `again` first. What it is set to is counted again under the lock.
    async fn follow(&self, billing: &TeamBilling, counted: u64, again: bool) -> Result<Passed, PlanError> {
        let team = &billing.team;
        if !again && billing.quantity == quantity(counted) {
            return Ok(Passed::default());
        }
        let lock = self.store.lock_billing(team).await?;
        let answer = self.follow_held(&lock, team, again).await;
        self.store.unlock_billing(lock).await;
        answer
    }

    /// The team's quantity, set to its count as read under its lock, unless it already is or its plan is off.
    async fn follow_held(
        &self,
        lock: &B::BillingLock,
        team: &TeamId,
        again: bool,
    ) -> Result<Passed, PlanError> {
        let mut billing = self.billing(team).await?;
        let mut moved = None;
        if again && billing.standing.is_on() {
            let kept = self.reread(lock, billing).await?;
            (billing, moved) = (kept.billing, kept.moved);
        }
        let wanted = quantity(self.connected(team).await?);
        let (Some(subscription), Some(item)) = (billing.subscription.clone(), billing.item.clone()) else {
            return Ok(Passed { quantity: None, moved });
        };
        if !billing.standing.is_on() || billing.quantity == wanted {
            return Ok(Passed { quantity: None, moved });
        }
        match self.stripe.set_quantity(&subscription, &item, wanted).await {
            Ok(read) => {
                self.keep(lock, billing, read).await?;
                Ok(Passed { quantity: Some(wanted), moved })
            }
            // Stripe changes no plan that has ended: what it says of it now is kept, or this would be asked, and
            // refused, every half minute for good.
            Err(refused @ (BillingError::Refused(_) | BillingError::NotFound(_))) => {
                let kept = self.reread(lock, billing).await?;
                if kept.billing.standing.is_on() {
                    return Err(refused.into());
                }
                Ok(Passed { quantity: None, moved: kept.moved })
            }
            Err(error) => Err(error.into()),
        }
    }
}
