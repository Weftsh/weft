//! `deployments.create`, `deployments.list`, `deployments.promote`, `projects.rollback`.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use weft_contracts::{DeployPlan, DeploymentView, MovingOverView, RunsOnView, StartDeploy, url_of};
use weft_domain::{
    Awake, EnvTarget, Project, ProjectId, Revision, RevisionId, RevisionStatus, ServerApps, ServerId,
    SpreadPhase,
};
use weft_ports::{ServerStore, SpreadStore};

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use crate::analytics::DryRun;
use crate::state::{AppState, Stores};
use crate::writing::writing;

pub(super) async fn start<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    // An empty body deploys the production branch.
    let input: StartDeploy = if body.is_empty() {
        StartDeploy::default()
    } else {
        serde_json::from_slice(&body).map_err(|e| {
            Failure::new(weft_contracts::ErrorCode::InvalidInput, format!("invalid deploy request: {e}"))
        })?
    };
    let project = state.projects().get(&team, &name).await?;
    super::abuse::refuse_taken_down(&state, &project).await?;
    let branch = input.branch.unwrap_or_else(|| project.production_branch.clone());
    // A team whose first app is live needs the plan for a new build, a dry run's included (decision 0087).
    state.may_build(&team).await?;
    if input.upload.is_some() && input.commit.is_some() {
        let both = weft_application::UploadsError::from(weft_domain::UploadRefused::CommitAndUpload);
        return Err(both.into());
    }
    if input.dry_run {
        let plan = plan(&state, &project, branch, input.commit).await?;
        return Ok((Extension(DryRun), Json(plan)).into_response());
    }
    // A folder uploaded to deploy (decision 0096), or the branch from the repository.
    let revision = match &input.upload {
        Some(upload) => writing(super::uploads::deploy(&state, &project, &branch, upload)).await?,
        None => writing(state.builds().deploy(&project, &branch, input.commit)).await?.0,
    };
    let mut view = DeploymentView::of(&project, &revision, false, &state.domains);
    // A deploy of the production branch is production's once ready: say where production is served, at its name on
    // the platform's domain where its own cannot be read now.
    if branch == project.production_branch
        && let Ok(Some(domain)) = super::canonical::verified_domain(&state, &project).await
    {
        view.url = format!("https://{domain}");
    }
    Ok((StatusCode::ACCEPTED, Json(view)).into_response())
}

/// What a deploy would do: the same checks, and nothing queued or placed.
async fn plan<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    branch: String,
    commit: Option<String>,
) -> Result<DeployPlan, Failure> {
    let ours: Vec<ProjectId> =
        state.projects().list(&project.team).await?.into_iter().map(|p| p.id).collect();
    let plan = state.builds().plan(project, &branch, commit.as_deref(), &ours).await?;
    let variables = state.env_vars().list(&project.id).await?;
    let production = plan.environment == EnvTarget::Production;
    let custom = super::canonical::verified_domain(state, project).await?.filter(|_| production);
    let url = custom.map_or_else(
        || url_of(project, &branch, production, &state.domains),
        |domain| format!("https://{domain}"),
    );
    Ok(DeployPlan {
        url,
        branch,
        commit,
        environment: plan.environment.to_string(),
        replaces: plan.replaces.map(|id| id.to_string()),
        variables: variables
            .into_iter()
            .filter(|v| v.targets.contains(&plan.environment))
            .map(|v| v.name.to_string())
            .collect(),
        server: plan.server.as_ref().ok().map(ToString::to_string),
        waits: plan.server.err().map(|why| why.to_string()),
    })
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<Vec<DeploymentView>>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    Ok(Json(views(&state, &project).await?))
}

pub(super) async fn promote<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
) -> Result<Json<DeploymentView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let id = RevisionId::parse(&id).map_err(|_| unknown(&id))?;
    let ours = state.projects().list(&team).await?;
    let found = state.deployments().get(&project.id, &id).await?;
    if found.is_some_and(|revision| revision.environment == EnvTarget::Preview) {
        // Promoting a preview is a new build (decision 0248), refused as any is.
        super::abuse::refuse_taken_down(&state, &project).await?;
        state.may_build(&team).await?;
    }
    let promoted = writing(state.builds().promote(&ours, &project, &id)).await?;
    if promoted.status == RevisionStatus::Building {
        return Ok(Json(DeploymentView::of(&project, &promoted, false, &state.domains)));
    }
    Ok(live(&state, &project, &promoted, false).await)
}

pub(super) async fn rollback<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<DeploymentView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let ours = state.projects().list(&team).await?;
    let target = writing(state.builds().rollback(&ours, &project)).await?;
    Ok(live(&state, &project, &target, true).await)
}

/// The deployment production points at now that it was moved to `moved`, and whether its server serves it yet. It has
/// moved, so an answer there is: where the rest about it cannot be read, what it was pointed at (decision 0031).
async fn live<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    moved: &Revision,
    rolled_back: bool,
) -> Json<DeploymentView> {
    let all = views(state, project).await.unwrap_or_default();
    let mut view = all.into_iter().find(|d| d.production).unwrap_or_else(|| {
        let mut view = DeploymentView::of(project, moved, true, &state.domains);
        view.rolled_back = rolled_back;
        view
    });
    // What cannot be read of its server is left out, as the rest is.
    let _ = super::standing_in::pointed(state, project, moved, &mut view).await;
    Json(view)
}

async fn views<S: Stores>(state: &AppState<S>, project: &Project) -> Result<Vec<DeploymentView>, Failure> {
    let list = state.deployments().list(&project.id).await?;
    let mut writes = super::disk::writes_of(state, &project.id).await?;
    let words = super::app_states::fresh(state, &project.team).await?;
    let mut apps = super::app_states::apps_of(&words, &project.id, state.clock.now());
    let mut views = Vec::with_capacity(list.revisions.len());
    for r in &list.revisions {
        let production = list.production.as_ref() == Some(&r.id);
        let mut view = DeploymentView::of(project, r, production, &state.domains);
        view.rolled_back = production && list.rolled_back;
        view.waits = waits(state, project, r).await?;
        view.refresh_timeline(state.clock.now());
        view.disk_writes = writes.remove(&r.id.to_string()).filter(|w| !w.is_empty());
        view.app = apps.remove(&r.id.to_string());
        if production {
            view.runs_on = runs_on(state, project, &r.id, &words).await?;
            let behind = MovingOverView::all(&words, &project.id, r.id.as_str());
            (view.moving_over, view.also_moving_over) =
                super::standing_in::of_production(behind, &view.runs_on);
        }
        views.push(view);
    }
    if let Some(domain) = super::canonical::verified_domain(state, project).await? {
        for view in &mut views {
            view.serve_at(&domain);
        }
    }
    Ok(views)
}

/// The servers `project`'s production runs on while it is spread across them (decision 0178): its home, then each
/// spread starting, serving or leaving, oldest first. None while it runs on its home alone. A serving spread whose
/// server says it does not run `live` yet (a deploy's build not fetched or made there) is `sending on`, as its router
/// sends that revision's visitors on to a server running it, or `catching up` where it says it serves the one before.
async fn runs_on<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    live: &RevisionId,
    words: &[ServerApps],
) -> Result<Vec<RunsOnView>, Failure> {
    let ids = [project.id.clone()];
    let mut spreads = state.servers.spreads_of(&ids).await.map_err(unavailable)?;
    spreads.retain(|s| s.phase.runs());
    if spreads.is_empty() {
        return Ok(Vec::new());
    }
    let placements = state.servers.placements_of(&ids).await.map_err(unavailable)?;
    let Some(home) = placements.into_iter().find(|p| p.environment == EnvTarget::Production) else {
        return Ok(Vec::new());
    };
    spreads.sort_by_key(|s| s.made_at);
    let home = RunsOnView { server: home.server.to_string(), runs_as: "home".to_owned() };
    let spread = spreads.into_iter().map(|s| {
        let runs_as = match s.phase {
            SpreadPhase::Serving if stands_in(words, &s.server, &project.id, live) => "catching up",
            SpreadPhase::Serving if !runs_live(words, &s.server, &project.id, live) => "sending on",
            phase => phase.as_str(),
        };
        RunsOnView { server: s.server.to_string(), runs_as: runs_as.to_owned() }
    });
    Ok(std::iter::once(home).chain(spread).collect())
}

/// Whether `server` runs `live` of `project` as far as its last fresh word goes: listed, not waking (a spread waking
/// has no replica listening yet) and not stopped for filling its disk (decision 0185). A server with no fresh word is
/// taken at the store's word, as serving.
fn runs_live(words: &[ServerApps], server: &ServerId, project: &ProjectId, live: &RevisionId) -> bool {
    let Some(word) = words.iter().find(|w| w.server == *server) else { return true };
    word.apps.iter().any(|app| {
        app.project == *project
            && app.revision == live.as_str()
            && !matches!(app.awake, Awake::Waking | Awake::Stopped)
    })
}

/// Whether `server` last said it serves another deployment of `project` in place of `live` (decision 0036).
fn stands_in(words: &[ServerApps], server: &ServerId, project: &ProjectId, live: &RevisionId) -> bool {
    let of_it = words.iter().filter(|word| word.server == *server).flat_map(|word| &word.apps);
    of_it.into_iter().any(|app| {
        app.project == *project
            && app.stands_in_for.as_ref().is_some_and(|other| other.revision == live.as_str())
    })
}

/// Why `revision` has not started building, when it is waiting and no server can take it now: what placement
/// says, as a dry run of a deploy would (`deployments.create` with `dry_run`).
pub(super) async fn waits<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    revision: &Revision,
) -> Result<Option<String>, Failure> {
    if revision.status != RevisionStatus::Building {
        return Ok(None);
    }
    let plan = state.builds().plan(project, &revision.branch, None, &[]).await?;
    Ok(plan.server.err().map(|why| why.to_string()))
}

fn unknown(id: &str) -> Failure {
    Failure::new(weft_contracts::ErrorCode::NotFound, format!("no deployment {id} in this project"))
}
