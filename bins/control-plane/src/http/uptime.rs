//! `uptime.get` (decision 0055): whether a project's production is up and since when, how much of the last day's
//! checks it answered, its outages and the last hour's checks.

use std::slice::from_ref;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use weft_application::{UptimeError, UptimeReport};
use weft_contracts::{CheckView, OutageView, UptimeView};
use weft_domain::{Check, Found, Outage, Timestamp};
use weft_ports::Clock;

use super::agent::unavailable;
use super::failure::Failure;
use super::{Team, project_list};
use crate::state::{AppState, Stores};

/// How far back the checks shown go: the share answered covers the whole day kept.
const SHOWN: Duration = Duration::from_secs(3_600);

pub(super) async fn get<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<UptimeView>, Failure> {
    let now = state.clock.now();
    let read = S::project_list(&state, &team, now).await.map_err(unavailable)?;
    let project = project_list::named(&state, &team, &read, &name).await?;
    if project.access.private {
        // Nothing checks it from outside, where it has no address (decision 0167): no checks to show.
        return Ok(Json(UptimeView {
            url: None,
            private: true,
            status: None,
            since: None,
            answered: 0,
            checked: 0,
            checks: Vec::new(),
            outages: Vec::new(),
        }));
    }
    let live = read.stands.iter().any(|stands| stands.project == project.id && stands.production.is_some());
    let domain = match live {
        true => project_list::last_known(&state, &read, from_ref(project), now).await.remove(&project.id),
        false => None,
    };
    let shown = super::canonical::Known(domain);
    let report =
        state.uptime_at(&shown).read(project, live).await.map_err(|UptimeError::Unavailable(why)| {
            Failure::new(
                weft_contracts::ErrorCode::Unavailable,
                format!("uptime cannot be read right now: {why}"),
            )
        })?;
    Ok(Json(view(report, now)))
}

fn view(report: UptimeReport, now: Timestamp) -> UptimeView {
    let UptimeReport { url, record, answered: (answered, checked) } = report;
    let shown_from = now.minus(SHOWN);
    UptimeView {
        url,
        private: false,
        status: record.standing.as_ref().map(|s| s.status.as_str().to_owned()),
        since: record.standing.as_ref().map(|s| s.since.as_millis()),
        answered: answered as u64,
        checked: checked as u64,
        checks: record.checks.iter().filter(|c| c.at > shown_from).map(check).collect(),
        outages: record.outages.iter().map(outage).collect(),
    }
}

fn check(check: &Check) -> CheckView {
    let (status, why) = match &check.found {
        Found::Answered { status, .. } => (Some(*status), None),
        Found::Failed { why, .. } => (None, Some(why.clone())),
    };
    CheckView {
        at: check.at.as_millis(),
        up: check.found.is_up(),
        status,
        why,
        took_ms: check.found.took_ms(),
    }
}

fn outage(outage: &Outage) -> OutageView {
    OutageView {
        started: outage.started.as_millis(),
        ended: outage.ended.map(Timestamp::as_millis),
        reason: outage.reason.clone(),
    }
}
