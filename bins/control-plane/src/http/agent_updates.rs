//! Agent updates (decision 0069): what a claim is told to do with its agent, and the operator's `agents.rollout`
//! and `agents.halt`. Only the operator's token reaches the two: the scope check in front of every route refuses
//! any other (`Guard::Operator`), and each handler asks again.

use std::collections::BTreeSet;

use axum::extract::{Extension, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use weft_application::{AgentUpdateError, Calling, RolloutOverview};
use weft_contracts::bounded::Name;
use weft_contracts::{AgentHello, ErrorCode, RolloutView, RouterApartView, StuckView, TookView, Update};
use weft_domain::{Caller, Health, Instruction, ServerId, Taken, TeamId};

use super::failure::Failure;
use crate::scopes::ONLY_THE_OPERATOR;
use crate::state::{AppState, Stores};

/// The most of what a server says it went back for that is kept: enough to read, never enough to fill the store.
const LONGEST_REASON: usize = 300;

/// The two operations' routes, merged into the API's under its token checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/agents/rollout", get(rollout::<S>))
        .route("/v1/agents/rollout/halt", post(halt::<S>))
}

/// What to tell `team`'s `server`'s agent, which called with `hello`: to take the release, to go back, or nothing. An
/// agent that says no version is moved by nothing. The rollout failing to answer never stops a claim: the
/// server gets its work, and is asked about the release at its next claim.
pub(super) async fn update_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Option<Update> {
    let runs = hello.version.as_deref()?;
    let why: Option<String> = hello.went_back.as_ref().map(|w| w.why.chars().take(LONGEST_REASON).collect());
    let went_back = hello.went_back.as_ref().zip(why.as_deref()).map(|(w, why)| (w.version.as_str(), why));
    let unanswered = hello.went_back.as_ref().is_some_and(|w| w.unanswered);
    let silent = hello.apps_silent.as_ref().map(|said| (&*said.version, each_once(&said.projects)));
    let apps_silent = silent.as_ref().map(|(version, projects)| (*version, projects.as_slice()));
    let updates_itself = hello.updates_itself;
    let calling = Calling { server, team, runs, updates_itself, went_back, unanswered, apps_silent };
    match state.agent_updates().heard(calling).await {
        Ok(told) => told.map(|told| match told.instruction {
            Instruction::Take => Update::Take { version: told.release, releases: state.releases_url.clone() },
            Instruction::GoBack => Update::GoBack,
        }),
        Err(error) => {
            tracing::warn!(%server, %error, "the agent rollout did not answer a server's claim");
            None
        }
    }
}

/// The ids of the projects an agent names, each once, in its order.
fn each_once(projects: &[Name]) -> Vec<&str> {
    let mut named = BTreeSet::new();
    projects.iter().map(|id| &**id).filter(|id| !id.is_empty() && named.insert(*id)).collect()
}

async fn rollout<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<RolloutView>, Failure> {
    operator(&caller)?;
    Ok(Json(view(state.agent_updates().overview().await.map_err(|e| unavailable(&e))?)))
}

async fn halt<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<RolloutView>, Failure> {
    operator(&caller)?;
    Ok(Json(view(state.agent_updates().halt().await.map_err(|e| unavailable(&e))?)))
}

/// Only the control plane's operator, whatever the scope check in front of the route let through.
pub(super) fn operator(caller: &Caller) -> Result<(), Failure> {
    match caller {
        Caller::Operator => Ok(()),
        _ => Err(Failure::new(ErrorCode::Forbidden, ONLY_THE_OPERATOR)),
    }
}

fn unavailable(error: &AgentUpdateError) -> Failure {
    Failure::new(ErrorCode::Unavailable, error.to_string())
}

/// A server that took the release, as the API says it.
pub(super) fn took(server: &ServerId, t: &Taken) -> TookView {
    TookView {
        server: server.to_string(),
        team: Some(t.team.to_string()),
        previous: t.previous.clone(),
        at: t.at,
        health: t.health.map(|h| Health::as_str(h).to_owned()),
        detail: t.detail.clone(),
    }
}

fn view(overview: RolloutOverview) -> RolloutView {
    let RolloutOverview { release, rollout, stopped, waiting, moved, cannot_update, routers_apart } =
        overview;
    let cannot_update = cannot_update
        .into_iter()
        .map(|r| StuckView { server: r.id.to_string(), team: r.team.to_string(), version: r.agent_version })
        .collect();
    let routers_apart = routers_apart
        .into_iter()
        .map(|(r, router)| RouterApartView {
            server: r.id.to_string(),
            team: r.team.to_string(),
            agent: r.agent_version,
            router,
        })
        .collect();
    let Some(rollout) = rollout else {
        let none = RolloutView {
            release,
            stage: None,
            halted: false,
            halted_because: None,
            started_at: None,
            waiting: None,
            moving: moved.len(),
            held_back: Vec::new(),
            took: Vec::new(),
            cannot_update,
            routers_apart,
        };
        return none;
    };
    let took = rollout.taken().iter().map(|(server, t)| took(server, t)).collect();
    RolloutView {
        release,
        stage: Some(rollout.stage.as_str().to_owned()),
        halted: stopped.is_some(),
        halted_because: stopped,
        started_at: Some(rollout.started_at),
        waiting,
        moving: moved.len(),
        held_back: rollout.held_back().into_iter().map(ToString::to_string).collect(),
        took,
        cannot_update,
        routers_apart,
    }
}
