//! `env.list`, `env.set`, `env.unset`, `env.pull`, `env.copy_from`. Export lives in `env_export`
//! (decision 0200). Values come in on `set` and go out on `pull` only (CLI). Listings and copy
//! preview never carry plaintext.

use std::collections::BTreeSet;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use weft_application::{EnvEdit, PlanError};
use weft_contracts::{
    CopyEnv, EnvChanged, EnvCopied, EnvList, EnvValues, EnvVarView, ErrorCode, RedeployView, SetEnv,
    UnsetEnv, url_of,
};
use weft_domain::{Caller, EnvTarget, Project, TeamId};

use super::Team;
use super::failure::Failure;
use crate::analytics::{DryRun, removal};
use crate::state::{AppState, Stores};

/// List, set, unset, pull, same-team copy, encrypted export (decision 0200).
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/env", get(list::<S>))
        .route("/v1/projects/{name}/env/copy-from", post(copy_from::<S>))
        .route("/v1/projects/{name}/env/export", post(super::env_export::export::<S>))
        .route("/v1/projects/{name}/env/{key}", put(set::<S>).delete(unset::<S>))
        .route("/v1/projects/{name}/env/values/{environment}", get(pull::<S>))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<EnvList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let variables = state
        .env_vars()
        .list(&project.id)
        .await?
        .into_iter()
        .map(|listing| EnvVarView {
            name: listing.name.to_string(),
            environments: listing.targets.iter().map(ToString::to_string).collect(),
            updated_at: listing.updated_at.as_millis(),
        })
        .collect();
    Ok(Json(EnvList { variables }))
}

pub(super) async fn set<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path((name, key)): Path<(String, String)>,
    body: Result<Json<SetEnv>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &name).await?;
    let targets = input.environments.unwrap_or_default();
    let vars = state.env_vars();
    let edit = EnvEdit {
        name: &key,
        value: &input.value,
        targets: &targets,
        only: input.only,
        reach: caller.reach(),
    };
    let set = if input.dry_run {
        vars.would_edit(&project.id, &edit).await?
    } else {
        vars.edit(&project.id, &edit).await?
    };
    let again = if input.no_redeploy {
        Again::default()
    } else {
        redeploy(&state, &team, &project, &set.changed(), input.dry_run).await
    };
    let changed = EnvChanged {
        name: set.name.to_string(),
        environments: set.targets.iter().map(ToString::to_string).collect(),
        replaced: set.replaced.iter().map(ToString::to_string).collect(),
        unchanged: set.unchanged.iter().map(ToString::to_string).collect(),
        removed_from: set.removed.iter().map(ToString::to_string).collect(),
        removed: None,
        dry_run: input.dry_run,
        redeploys: again.redeploys,
        kept: again.kept,
    };
    Ok(answer(changed))
}

pub(super) async fn unset<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, key)): Path<(String, String)>,
    query: Result<Query<UnsetEnv>, QueryRejection>,
) -> Result<Response, Failure> {
    let Query(query) = query?;
    let project = state.projects().get(&team, &name).await?;
    let vars = state.env_vars();
    let targets: BTreeSet<EnvTarget> = vars
        .list(&project.id)
        .await?
        .into_iter()
        .find(|listing| listing.name.as_str() == key)
        .map(|listing| listing.targets.into_iter().collect())
        .unwrap_or_default();
    let removed = if query.dry_run {
        vars.would_unset(&project.id, &key).await?
    } else {
        vars.unset(&project.id, &key).await?
    };
    let again = if query.no_redeploy || !removed {
        Again::default()
    } else {
        redeploy(&state, &team, &project, &targets, query.dry_run).await
    };
    let changed = EnvChanged {
        name: key,
        environments: Vec::new(),
        replaced: Vec::new(),
        unchanged: Vec::new(),
        removed_from: Vec::new(),
        removed: Some(removed),
        dry_run: query.dry_run,
        redeploys: again.redeploys,
        kept: again.kept,
    };
    Ok(answer(changed))
}

/// What a change deployed again, and what it left on the old values.
#[derive(Default)]
pub(super) struct Again {
    pub(super) redeploys: Vec<RedeployView>,
    pub(super) kept: Vec<String>,
}

/// Deploys again what each environment in `targets` runs, so it takes the change (decision 0109); in a dry run, says
/// what it would deploy. The change itself is made by now, so what stops a deploy is said in `kept`, never an error:
/// a project taken down or stopped, a team that needs the plan for a build, a deploy the queue refused, a store out of
/// reach.
pub(super) async fn redeploy<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: &Project,
    targets: &BTreeSet<EnvTarget>,
    dry_run: bool,
) -> Again {
    let nothing = |why: String| format!("Nothing was deployed again: {why}. Deploy to take the change");
    let targets: Vec<EnvTarget> = targets.iter().copied().collect();
    let refused = match weft_application::takedown_refusal(&*state.reports, project).await {
        Ok(Some(why)) => Some(why),
        Err(error) => Some(error.to_string()),
        Ok(None) => match super::stopped_deploys::deploys_no_change(project) {
            Some(stopped) => Some(stopped),
            None => match state.may_build(team).await {
                Ok(()) => None,
                Err(PlanError::NeedsPlan(needs)) => Some(needs.to_string()),
                Err(other) => Some(other.to_string()),
            },
        },
    };
    let builds = state.builds();
    let chosen = match builds.would_redeploy(project, &targets).await {
        Ok(chosen) => chosen,
        Err(error) => return Again { redeploys: Vec::new(), kept: vec![nothing(error.to_string())] },
    };
    let mut kept: Vec<String> = chosen.kept.iter().map(ToString::to_string).collect();
    if let Some(why) = refused {
        if !chosen.deploy.is_empty() {
            kept.push(format!("Nothing was deployed again: {why}"));
        }
        return Again { redeploys: Vec::new(), kept };
    }
    // Where its own domain cannot be read now, production is at its name on the platform's.
    let custom = super::canonical::verified_domain(state, project).await.unwrap_or_default();
    let view = |redeploy: &weft_domain::redeploys::Redeploy, deployment: Option<String>| RedeployView {
        environment: redeploy.environment.to_string(),
        url: match &custom {
            Some(domain) if redeploy.environment == EnvTarget::Production => format!("https://{domain}"),
            _ => url_of(
                project,
                &redeploy.branch,
                redeploy.environment == EnvTarget::Production,
                &state.domains,
            ),
        },
        branch: redeploy.branch.clone(),
        commit: redeploy.commit.clone(),
        deployment,
    };
    if dry_run {
        let redeploys = chosen.deploy.iter().map(|redeploy| view(redeploy, None)).collect();
        return Again { redeploys, kept };
    }
    match builds.redeploy(project, &targets).await {
        Ok(done) => {
            let redeploys =
                done.made.iter().map(|(redeploy, revision)| view(redeploy, Some(revision.id.to_string())));
            Again {
                redeploys: redeploys.collect(),
                kept: done.kept.iter().map(ToString::to_string).collect(),
            }
        }
        Err(error) => {
            kept.push(nothing(error.to_string()));
            Again { redeploys: Vec::new(), kept }
        }
    }
}

/// The answer to a set or an unset; a dry run's is marked, and an unset's that found nothing, so the audit trail writes it
/// down as not done.
fn answer(changed: EnvChanged) -> Response {
    if changed.dry_run {
        (Extension(DryRun), Json(changed)).into_response()
    } else {
        removal(changed.removed != Some(false), changed)
    }
}

pub(super) async fn pull<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, environment)): Path<(String, String)>,
) -> Result<Json<EnvValues>, Failure> {
    let target =
        EnvTarget::parse(&environment).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let project = state.projects().get(&team, &name).await?;
    let values = state.env_vars().values_for_build(&project.id, target).await?;
    Ok(Json(EnvValues { environment: target.to_string(), values }))
}

pub(super) async fn copy_from<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<CopyEnv>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(input) = body?;
    let target = EnvTarget::parse(&input.environment)
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let project = state.projects().get(&team, &name).await?;
    // Same team only: another team's project is not found for this caller (decision 0041 / 0198).
    let source = state.projects().get(&team, &input.from).await?;
    let keys: Vec<String> = input
        .keys
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_owned)
        .collect();
    let vars = state.env_vars();
    let done = vars.copy_from(&source.id, &project.id, target, &keys, input.overwrite, input.dry_run).await?;
    let touched: BTreeSet<EnvTarget> = if done.copied.is_empty() && done.overwritten.is_empty() {
        BTreeSet::new()
    } else {
        BTreeSet::from([target])
    };
    let again = if input.no_redeploy || touched.is_empty() {
        Again::default()
    } else {
        redeploy(&state, &team, &project, &touched, input.dry_run).await
    };
    let copied = EnvCopied {
        from: input.from,
        environment: target.to_string(),
        copied: done.copied.iter().map(ToString::to_string).collect(),
        overwritten: done.overwritten.iter().map(ToString::to_string).collect(),
        skipped: done.skipped.iter().map(ToString::to_string).collect(),
        dry_run: input.dry_run,
        redeploys: again.redeploys,
        kept: again.kept,
    };
    if copied.dry_run {
        Ok((Extension(DryRun), Json(copied)).into_response())
    } else {
        Ok(Json(copied).into_response())
    }
}

#[cfg(test)]
#[path = "env_edit_tests.rs"]
mod edit_tests;
