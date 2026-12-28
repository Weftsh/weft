//! The uptime loop (decision 0055, `specs/tla/Uptime.tla`): every production checked from outside once a minute,
//! on every control plane that runs, with no lock between them, since each minute's check is claimed in the
//! store before it is made. A production that goes down or comes back is written once to its team's activity log
//! (by the use case) and sent as an analytics event (here).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use weft_adapter_fetch::HttpProbe;
use weft_application::{CanonicalProduction, Checked, Uptime, UptimeError};
use weft_domain::{CHECK_MINUTE_MS, Found, Project, ProjectId, Property, UptimeChange};
use weft_ports::{AbuseStore, Clock, UptimeProbe};

use crate::side_by_side::each_in_its_turns;
use crate::state::{AppState, Stores};
use crate::team_turns::TeamTurns;
use crate::uptime_places::{Pass, each_team_in_turn};

/// The analytics events of a production going down and coming back.
pub const PRODUCTION_DOWN: &str = "production_down";
pub const PRODUCTION_UP: &str = "production_up";

/// The most productions checked together for one team, and for all. One that answers is done in well under a second; one
/// that does not holds a socket for ten, so a team with a great many of those waits for its own and nobody else does.
const EACH_TEAM: usize = 64;
const ALL_TEAMS: usize = 500;

/// The uptime use case over this control plane's stores.
pub type UptimeOf<'a, S, N = AppState<S>> =
    Uptime<'a, <S as Stores>::Projects, <S as Stores>::Deployments, <S as Stores>::Uptime, dyn Clock, N>;

impl<S: Stores> AppState<S> {
    /// The use case for one project by itself, which has a domain looked at before production is said to be there. The
    /// loop reads where every production is at once (`read_ahead`).
    pub fn uptime(&self) -> UptimeOf<'_, S> {
        self.uptime_at(self)
    }

    /// The use case with production where `canonical` says.
    pub(crate) fn uptime_at<'a, N: CanonicalProduction>(&'a self, canonical: &'a N) -> UptimeOf<'a, S, N> {
        Uptime {
            projects: &*self.projects,
            deployments: &*self.deployments,
            store: &*self.uptime,
            clock: &*self.clock,
            platform_domain: &self.domains.platform,
            canonical,
        }
    }
}

/// How checks reach production: from the internet, to public addresses only; or every one to `via`
/// (`WEFT_UPTIME_VIA`, `http://<address>:<port>`) with production's name as its host, for an operator whose
/// control plane and server share a machine or a private network.
pub fn probe(via: Option<&str>) -> Result<HttpProbe, String> {
    match via.filter(|via| !via.is_empty()) {
        Some(via) => HttpProbe::via(via),
        None => HttpProbe::new().map_err(|e| e.to_string()),
    }
}

/// What one check came to, or why it could not be made.
type CameTo = Result<Option<Checked>, String>;

/// One check of every production not yet checked this minute, side by side: what each found. One project's failure never
/// keeps the others from their check.
pub async fn check_every_production<S: Stores, B: UptimeProbe + 'static>(
    state: &AppState<S>,
    probe: &Arc<B>,
) -> Vec<(Project, CameTo)> {
    check_in_turns(state, probe, &TeamTurns::new(EACH_TEAM, ALL_TEAMS), &mut BTreeSet::new()).await
}

/// The same, in `turns`: those of a team in `late`, which the minute before had no time for, before its others, and then
/// `late` is what this one had none for. The database is asked in the few places of a `Pass` alone, and none is held
/// while a production is.
async fn check_in_turns<S: Stores, B: UptimeProbe + 'static>(
    state: &AppState<S>,
    probe: &Arc<B>,
    turns: &TeamTurns,
    late: &mut BTreeSet<ProjectId>,
) -> Vec<(Project, CameTo)> {
    // All that is read for the pass is read before a minute is claimed: one claimed and not checked is checked by no
    // other control plane either.
    let pass = Arc::new(Pass::begin(&state.database.uptime_places, Instant::now()));
    let read = pass.read(async {
        let due = to_check(state).await?;
        let ahead = state.read_ahead(&due).await?;
        Ok::<_, UptimeError>((due, Arc::new(ahead)))
    });
    let (mut due, ahead) = match read.await {
        Ok(read) => read,
        Err(error) => {
            tracing::error!(%error, "no production was checked this minute");
            return Vec::new();
        }
    };
    due.sort_by_key(|project| !late.contains(&project.id));
    *late = due.iter().map(|project| project.id.clone()).collect();
    let checks = each_team_in_turn(due, |project| &project.team).into_iter().map(|project| {
        let (state, probe, ahead) = (state.clone(), Arc::clone(probe), Arc::clone(&ahead));
        let pass = Arc::clone(&pass);
        let turns = turns.of(&project.team).to_vec();
        let check = async move {
            let uptime = state.uptime_at(&*ahead);
            let (under_way, claimed) = pass.claim(&project.team, uptime.claim(&project)).await?;
            let looked = async {
                let Some(claimed) = claimed? else { return Ok(None) };
                uptime.look(&project, claimed, &*probe).await.map(Some)
            };
            let looked: Result<_, UptimeError> = looked.await;
            let checked = match looked {
                Ok(Some(looked)) => {
                    pass.keep(under_way, uptime.keep(&project, looked, &*state.activity)).await?.map(Some)
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            if let Ok(Some(Checked { check, change: Some(change) })) = &checked {
                tell(&state, &project, &check.found, change);
            }
            Some((project, checked.map_err(|e| e.to_string())))
        };
        (turns, check)
    });
    let checked: Vec<_> = each_in_its_turns(checks).await.into_iter().flatten().flatten().collect();
    for (project, _) in &checked {
        late.remove(&project.id);
    }
    checked
}

/// The productions a pass checks.
async fn to_check<S: Stores>(state: &AppState<S>) -> Result<Vec<Project>, UptimeError> {
    let mut due = state.uptime().due().await?;
    // A project taken down (decision 0089) has no name in DNS and no route: a check would find it down and tell its
    // team so, when they were already told why. It is checked again once it is put back.
    let taken_down: BTreeSet<ProjectId> =
        // ast-grep-ignore: every-teams-rows-for-one -- the pass checks the productions of every team.
        state.reports.taken_down().await?.into_iter().map(|takedown| takedown.project).collect();
    // A private project (decision 0167) has no public address: outside, its names are not in DNS and the router answers
    // them 404, so a check from there would say nothing true of it, and could tell its team it is down.
    // Nor of one its team stopped, which answers nobody on purpose, until it is started again.
    due.retain(|project| {
        !taken_down.contains(&project.id) && !project.access.private && project.stopped.is_none()
    });
    Ok(due)
}

/// Sends `change` as an analytics event. Why no answer came is in the activity log alone: those words may name the
/// address asked, which holds the project's name or its domain (decision 0028).
fn tell<S: Stores>(state: &AppState<S>, project: &Project, found: &Found, change: &UptimeChange) {
    let mut properties = BTreeMap::from([("project".to_owned(), (&project.id).into())]);
    let event = match change {
        UptimeChange::Down { .. } => {
            let reason = match found {
                Found::Answered { status, .. } => Property::from(*status),
                Found::Failed { .. } => "no_answer".into(),
            };
            properties.insert("reason".to_owned(), reason);
            PRODUCTION_DOWN
        }
        UptimeChange::Up { down_for, .. } => {
            properties.insert("down_seconds".to_owned(), down_for.as_secs().into());
            PRODUCTION_UP
        }
    };
    state.capture(&project.team, event, properties);
}

/// Says what changed at `project`'s check, or why it was not made.
fn say(project: &Project, checked: CameTo) {
    match checked {
        Ok(Some(Checked { change: Some(change), .. })) => {
            tracing::info!(name = %project.name, ?change, "a production went down or came back");
        }
        Ok(_) => {}
        Err(error) => tracing::error!(name = %project.name, error, "a production was not checked"),
    }
}

/// Checks every production a second into each minute until the process stops, saying in its log what
/// changed.
pub async fn run<S: Stores, B: UptimeProbe + 'static>(state: AppState<S>, probe: B) {
    let (probe, turns) = (Arc::new(probe), TeamTurns::new(EACH_TEAM, ALL_TEAMS));
    let mut late = BTreeSet::new();
    loop {
        let into = state.clock.now().as_millis() % CHECK_MINUTE_MS;
        tokio::time::sleep(Duration::from_millis(CHECK_MINUTE_MS - into + 1_000)).await;
        for (project, checked) in check_in_turns(&state, &probe, &turns, &mut late).await {
            say(&project, checked);
        }
        if !late.is_empty() {
            tracing::warn!(
                productions = late.len(),
                "no time this minute for some productions: first in the next"
            );
        }
    }
}

#[cfg(test)]
#[path = "uptime_tests.rs"]
mod tests;
