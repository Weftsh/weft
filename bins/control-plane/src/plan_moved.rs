//! What analytics is told as a team's plan starts or lapses (decisions 0028 and 0087): what the plan costs a month, for
//! how many servers, and whether a discount runs. Never who, and no id of Stripe's.

use std::collections::BTreeMap;

use weft_application::{PlanError, PlanMoved};
use weft_domain::billing::{PriceTiers, monthly};
use weft_domain::{TeamBilling, TeamId, Timestamp, running};

use crate::state::{AppState, Stores};

impl<S: Stores> AppState<S> {
    /// `plan_started` or `plan_lapsed` for `team`, when its plan moved to one. What it carries is read on the side, so
    /// that nobody who pays, and nothing of Stripe's, waits for it or fails with it.
    pub(crate) fn capture_plan(&self, team: &TeamId, moved: Option<PlanMoved>) {
        let event = match moved {
            Some(PlanMoved::Started) => "plan_started",
            Some(PlanMoved::Lapsed) => "plan_lapsed",
            Some(PlanMoved::Declined) | None => return,
        };
        if self.analytics.is_none() {
            return;
        }
        let (state, team) = (self.clone(), team.clone());
        crate::loops::aside(async move {
            let Some(plan) = state.plan() else { return };
            let (servers, billing) = (plan.connected(&team).await, plan.billing(&team).await);
            state.capture(&team, event, about(&team, servers, billing, state.clock.now()));
        });
    }
}

/// What the event carries: the price of `servers` before any discount, and whether one in `billing` runs at `now`. The
/// kept plan is asked, since what a person is shown has no discounts once a plan is off. What could not be read is left
/// out, and the log says why.
pub(crate) fn about(
    team: &TeamId,
    servers: Result<u64, PlanError>,
    billing: Result<TeamBilling, PlanError>,
    now: Timestamp,
) -> BTreeMap<String, String> {
    let plan = PriceTiers::plan();
    let mut about = BTreeMap::from([
        ("currency".to_owned(), plan.currency.to_ascii_uppercase()),
        ("interval".to_owned(), plan.interval),
    ]);
    match servers {
        Ok(servers) => {
            let cents = monthly(servers).cents;
            about.insert("servers".to_owned(), servers.to_string());
            about.insert("monthly_usd".to_owned(), format!("{}.{:02}", cents / 100, cents % 100));
        }
        Err(error) => tracing::warn!(%team, %error, "a plan's event does not say its servers and price"),
    }
    match billing {
        Ok(billing) => {
            let discounted = !running(&billing.discounts, now).is_empty();
            about.insert("discounted".to_owned(), discounted.to_string());
        }
        Err(error) => tracing::warn!(%team, %error, "a plan's event does not say whether it is discounted"),
    }
    about
}
