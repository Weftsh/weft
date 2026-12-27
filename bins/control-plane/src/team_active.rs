//! Says once a UTC day to product analytics which teams still run an app or pay for a plan (decision 0028,
//! `specs/tla/TeamActive.tla`), so that a team whose app is stable and rarely deployed is not taken for one that left.
//! Every control plane looks, and the day is taken in the store before the event is sent: one that is not sent is
//! logged and not tried again. Nothing is looked at while no analytics are set.

use std::collections::BTreeMap;
use std::time::Duration;

use weft_application::{Active, TeamActive};
use weft_domain::Property;
use weft_ports::Clock;

use crate::state::{AppState, Stores};

pub const TEAM_ACTIVE: &str = "team_active";

/// How soon after its start a control plane looks, which every merge starts again, and how often from then on: a team that
/// has its first app live, or a server that calls again, is heard of the same day.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_secs(30 * 60);

type TeamActiveOf<'a, S> = TeamActive<
    'a,
    <S as Stores>::Projects,
    <S as Stores>::Deployments,
    <S as Stores>::Servers,
    <S as Stores>::Abuse,
    <S as Stores>::Billing,
    <S as Stores>::Idempotency,
    dyn Clock,
>;

impl<S: Stores> AppState<S> {
    fn team_active(&self) -> TeamActiveOf<'_, S> {
        TeamActive {
            projects: &*self.projects,
            deployments: &*self.deployments,
            servers: &*self.servers,
            reports: &*self.reports,
            billing: self.stripe.is_some().then_some(&*self.billing),
            claims: &*self.idempotency,
            clock: &*self.clock,
        }
    }
}

pub async fn run<S: Stores>(state: AppState<S>) {
    tokio::time::sleep(FIRST_LOOK).await;
    loop {
        pass(&state).await;
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// One look at every team, in as many reads for all as for one. Where one of them fails every team is left for the next
/// look. A team whose day cannot be taken is left alone, and keeps no other from being heard of.
pub(crate) async fn pass<S: Stores>(state: &AppState<S>) {
    if state.analytics.is_none() {
        return;
    }
    let active = state.team_active();
    let looked = match active.look().await {
        Ok(looked) => looked,
        Err(error) => {
            tracing::error!(%error, "no team was looked at for whether it is active");
            return;
        }
    };
    for (team, has) in looked {
        match active.take(&team).await {
            Ok(true) => state.capture(&team, TEAM_ACTIVE, about(has)),
            Ok(false) => {}
            Err(error) => tracing::error!(%team, %error, "the day of an active team could not be taken"),
        }
    }
}

fn about(active: Active) -> BTreeMap<String, Property> {
    BTreeMap::from([
        ("live_apps".to_owned(), active.live_apps.into()),
        ("servers".to_owned(), active.servers.into()),
        ("paying".to_owned(), active.paying.into()),
    ])
}

#[cfg(test)]
#[path = "team_active_tests.rs"]
mod tests;
