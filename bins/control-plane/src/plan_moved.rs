//! What analytics is told as a team's plan starts or lapses (decisions 0028 and 0087): what the plan costs a month, for
//! how many servers, and whether a discount runs. Never who, and no id of Stripe's.

use std::collections::BTreeMap;

use weft_application::PlanError;
use weft_domain::billing::{CURRENCY, monthly};
use weft_domain::{Property, TeamBilling, TeamId, Timestamp, running};

use crate::state::{AppState, Stores};

impl<S: Stores> AppState<S> {
    /// Sends `event` for `team` with what its plan costs. That is read on the side, so that nobody who pays, and nothing
    /// of Stripe's, waits for it or fails with it.
    pub(crate) fn capture_with_price(&self, team: &TeamId, event: &'static str) {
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
) -> BTreeMap<String, Property> {
    let mut about =
        BTreeMap::from([("currency".to_owned(), CURRENCY.into()), ("interval".to_owned(), "month".into())]);
    match servers {
        Ok(servers) => {
            about.insert("servers".to_owned(), servers.into());
            about.insert("monthly_usd".to_owned(), Property::money(monthly(servers).cents));
        }
        Err(error) => tracing::warn!(%team, %error, "a plan's event does not say its servers and price"),
    }
    match billing {
        Ok(billing) => {
            let discounted = !running(&billing.discounts, now).is_empty();
            about.insert("discounted".to_owned(), discounted.into());
        }
        Err(error) => tracing::warn!(%team, %error, "a plan's event does not say whether it is discounted"),
    }
    about
}
