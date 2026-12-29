//! What each server says of the apps it serves (decision 0097): the agent route that keeps its word
//! (`POST /v1/agent/apps`), and what each deployment and server shows of the words still fresh.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use weft_application::{LedBy, MovesLed, Said, ServedError, SpreadsServed};
use weft_contracts::{AppView, AppsReport, EndedProject, ErrorCode, StatesView};
use weft_domain::{
    Awake, OurDomains, OverMemory, Project, ProjectId, ServerApp, ServerApps, ServerId, ServerRecord,
    Standing, TeamId, Timestamp, failover, most_awake,
};
use weft_ports::{AppStateStore, AppStateStoreError, Clock, ProjectStore, ServerStore};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use super::metrics::{known_deployments, pair};
use crate::state::{AppState, Stores};

/// How long a server's word on its apps holds: three times how often an agent says it all, changed or not.
pub(super) const FRESH_MS: u64 = 3 * 60_000;

impl From<AppStateStoreError> for Failure {
    fn from(error: AppStateStoreError) -> Self {
        Self::new(ErrorCode::Unavailable, error.to_string())
    }
}

/// Keeps an agent's word on the apps its server serves, in place of what that server said before. An app of a
/// project that is not its team's (decision 0041), of a revision that is not one of the project's deployments, or in
/// a state that is not one, is left out; the answer counts those kept. A spread starting on the server serves once
/// its word says that the production's current revision runs there and that it lacks no certificate the home has, and a
/// move onto it is led once its word says that it has the last certificate that was lacking. A stopped project waits for
/// the server no more once its word names that very stop (decision 1829).
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<AppsReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let server = agent.speaking_for(&state, &report.server).await?;
    let ours = state.projects().list(&agent.team).await?;
    let named = report.apps.iter().filter_map(|app| pair(&app.project, &app.revision));
    let known = known_deployments(&state, &ours, named).await?;
    let now = state.clock.now();
    let mut apps = Vec::new();
    for app in report.apps {
        let named = pair(&app.project, &app.revision).filter(|pair| known.contains(pair));
        let (Some((project, revision)), Some(awake)) = (named, Awake::parse(&app.state)) else { continue };
        apps.push(ServerApp {
            project,
            revision: revision.to_string(),
            awake,
            last_visit: app.last_visit.map(Timestamp::from_millis),
            freeze_after: app.freeze_after_seconds.map(std::time::Duration::from_secs),
            stands_in_for: app.stands_in_for.and_then(weft_contracts::ReportedStandIn::kept),
            over_memory: app.over_memory.and_then(|over| over.kept(now)),
        });
    }
    let kept = apps.len();
    let said = ServerApps { server, at: now, apps, tls: report.tls };
    state.app_states.record(&agent.team, said.clone()).await?;
    end_stops(&state, &said.server, &ours, &report.stopped).await?;
    // A spread that serves is one that the names and the app's other routers send to: every server of the team reads its
    // table again.
    if serve_spreads(&state, &agent.team, &said, report.answers_sent_on_challenges, &ours).await? {
        state.changes.announce(Some(&agent.team)).await;
    }
    if lead_moves(&state, &agent.team, Some(&said.server), LedBy::Certificates).await? {
        state.changes.announce(Some(&agent.team)).await;
    }
    Ok(Json(serde_json::json!({ "kept": kept })))
}

/// Takes `server` out of what each stopped one of its team's `projects` waits for, where its word says that nothing of it
/// has run there since that stop: a number of another stop is of an earlier word (`specs/tla/ProjectStop.tla`, `OwnWord`).
/// Where it says nothing new, that asks the database nothing.
async fn end_stops<S: Stores>(
    state: &AppState<S>,
    server: &ServerId,
    projects: &[Project],
    ended: &[EndedProject],
) -> Result<(), Failure> {
    for project in projects {
        let Some(stop) = project.stopped.as_ref().filter(|stop| stop.waits.contains(server)) else {
            continue;
        };
        if ended.iter().any(|word| *word.project == *project.id.as_str() && word.number == stop.number) {
            state
                .projects
                .ended_on(&project.id, server, stop.number)
                .await
                .map_err(super::agent::unavailable)?;
        }
    }
    Ok(())
}

/// Makes each spread starting on the server that `said` this serve once it may (decision 0178), and says whether any
/// does now. Where none starts, that takes one read.
async fn serve_spreads<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    said: &ServerApps,
    answers_sent_on: bool,
    projects: &[Project],
) -> Result<bool, Failure> {
    let spreads = SpreadsServed {
        servers: &*state.servers,
        deployments: &*state.deployments,
        domains: &*state.custom_domains,
        ours: OurDomains { platform: &state.domains.platform, previews: &state.domains.previews },
    };
    let unavailable = |error: ServedError| Failure::new(ErrorCode::Unavailable, error.to_string());
    let starting = spreads.starting(said).await.map_err(unavailable)?;
    if starting.is_empty() {
        return Ok(false);
    }
    let words = fresh(state, team).await?;
    let said = Said { word: said, answers_sent_on, projects, words: &words };
    Ok(!spreads.said(said, &starting).await.map_err(unavailable)?.is_empty())
}

/// Leads the visitors of each of `team`'s moving apps to its new server where `by` allows it (decision 0071), of moves
/// onto `onto` alone where it is given, and says whether it led any. Where none waits, that takes one read.
pub(crate) async fn lead_moves<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    onto: Option<&ServerId>,
    by: LedBy,
) -> Result<bool, Failure> {
    let moves = MovesLed {
        team,
        servers: &*state.servers,
        projects: &*state.projects,
        deployments: &*state.deployments,
        domains: &*state.custom_domains,
        activity: &*state.activity,
        ours: OurDomains { platform: &state.domains.platform, previews: &state.domains.previews },
        clock: &*state.clock,
    };
    let waiting = moves.waiting(onto).await.map_err(super::agent::unavailable)?;
    if waiting.is_empty() {
        return Ok(false);
    }
    let words = fresh(state, team).await?;
    moves.lead(&waiting, &words, by).await.map_err(super::agent::unavailable)
}

/// What `team`'s servers said of their apps in the last three minutes, but for servers whose agent has been quiet as
/// long as a failover waits, offline or not: their word is older than their silence, and a failed one's apps may
/// have started on another by then (decision 0177). Nor for a server that was removed, which serves nothing.
pub(super) async fn fresh<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<Vec<ServerApps>, Failure> {
    let servers = state.servers.list(team).await.map_err(super::agent::unavailable)?;
    let now = state.clock.now();
    let words = state.app_states.read(team, since(now)).await?;
    Ok(fresh_among(words, &servers, now))
}

/// Since when a server's word on its apps still holds at `now`.
pub(super) fn since(now: Timestamp) -> Timestamp {
    Timestamp::from_millis(now.as_millis().saturating_sub(FRESH_MS))
}

/// `fresh`, given the team's servers and their words since `since`.
pub(super) fn fresh_among(
    words: Vec<ServerApps>,
    servers: &[ServerRecord],
    now: Timestamp,
) -> Vec<ServerApps> {
    let cutoff = failover::cutoff(now);
    let past = |s: &ServerRecord| s.standing == Standing::Retired || s.last_seen <= cutoff;
    let gone = |id: &ServerId| servers.iter().any(|s| s.id == *id && past(s));
    words.into_iter().filter(|word| !gone(&word.server)).collect()
}

/// What each of `project`'s deployments is doing, by revision, as the servers serving it last said: the most awake
/// word where two servers serve it (an app moving), and of its memory what all of them say together.
pub(super) fn apps_of(
    words: &[ServerApps],
    project: &ProjectId,
    now: Timestamp,
) -> BTreeMap<String, AppView> {
    let mut said: BTreeMap<&str, Vec<(&ServerId, &ServerApp)>> = BTreeMap::new();
    for word in words {
        for app in word.apps.iter().filter(|app| app.project == *project) {
            said.entry(app.revision.as_str()).or_default().push((&word.server, app));
        }
    }
    said.into_iter()
        .filter_map(|(revision, words)| {
            let over_memory = OverMemory::together(words.iter().filter_map(|(_, app)| app.over_memory), now);
            let (server, app) = most_awake(words)?;
            Some((revision.to_owned(), AppView::of(server, app, over_memory, now)))
        })
        .collect()
}

/// How many apps each server serves in each state, by the words still fresh.
pub(super) fn states_of(words: &[ServerApps], now: Timestamp) -> BTreeMap<String, StatesView> {
    words.iter().map(|word| (word.server.to_string(), word.counts(now).into())).collect()
}
