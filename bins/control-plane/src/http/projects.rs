//! `projects.create`, `projects.list`, `projects.get`, `projects.update` (its root directory, its production
//! branch: decision 0065, and when its apps freeze: decision 0051).

use std::collections::BTreeMap;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use weft_adapter_postgres::Deletion;
use weft_application::{AbuseError, NewProject};
use weft_contracts::{
    CreateProject, DeploymentView, ErrorCode, ProjectDeleted, ProjectView, TakedownView, UpdateProject,
};
use weft_domain::abuse::Takedown;
use weft_domain::allowance::Added;
use weft_domain::reputation::{reads_like_a_sign_in, sign_in_refusal};
use weft_domain::{Caller, Project, ProjectId, RepoRef, RevisionId, TeamId};
use weft_ports::{AbuseStore, Standing};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<CreateProject>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectView>), Failure> {
    let Json(input) = body?;
    if state.open_sign_up {
        screen_name(&input.name)?;
    }
    let production_branch = match input.production_branch.filter(|b| !b.trim().is_empty()) {
        Some(branch) => Some(branch),
        None => default_branch(&state, &team, &input.repo).await,
    };
    let new = NewProject {
        name: input.name,
        repo: input.repo,
        root_directory: input.root_directory,
        production_branch,
        dockerfile_path: input.dockerfile_path,
        node_version: input.node_version,
    };
    let project =
        super::allowance::within(&state, &team, Added::Project, state.projects().create(&team, &new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(ProjectView::of(&project, &state.domains.platform, state.freeze_previews_after)),
    ))
}

/// On a control plane open to sign-up, a name that reads like a brand's sign-in page is refused (decision 0089): a
/// free name on Weft's domain is what a phishing page wants.
pub(super) fn screen_name(name: &str) -> Result<(), Failure> {
    let name = name.trim();
    match reads_like_a_sign_in(name) {
        Some(brand) => Err(Failure::new(ErrorCode::InvalidInput, sign_in_refusal(name, brand))),
        None => Ok(()),
    }
}

/// The repository's default branch, when one of the team's own installations of Weft's GitHub App covers it
/// (decision 0065). GitHub not answering leaves it to `main`, said in the log: making a project never waits on it.
async fn default_branch<S: Stores>(state: &AppState<S>, team: &TeamId, repo: &str) -> Option<String> {
    let app = state.weft_app.as_ref()?;
    let repo = RepoRef::parse(repo).ok()?;
    match app.apps().default_branch(team, &repo).await {
        Ok(named) => named,
        Err(error) => {
            tracing::warn!(%repo, %error, "GitHub did not say the default branch, so production's is main");
            None
        }
    }
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Vec<ProjectView>>, Failure> {
    let ours = state.projects().list(&team).await?;
    let mut projects = ours.clone();
    // A client a person let read some projects is told of no other (decision 0241).
    if let Caller::Reader { reads, .. } = &caller {
        projects.retain(|project| reads.reaches(&project.id));
    }
    let stands = stands(&state, &projects).await?;
    let newest = stands.iter().filter_map(|stands| stands.newest.as_ref());
    let waits = super::waits::among(&state, &team, &ours, &caller, newest).await?;
    Ok(Json(standing(&state, &projects, stands, waits).await?))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    Ok(Json(one(&state, project, &caller).await?))
}

pub(super) async fn update<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
    body: Result<Json<UpdateProject>, JsonRejection>,
) -> Result<Json<ProjectView>, Failure> {
    let Json(input) = body?;
    let projects = state.projects();
    let (previews, production) = (input.freeze_previews.as_deref(), input.freeze_production.as_deref());
    // A freeze, a branch or a build setting that cannot be read is refused before anything is changed, the root
    // directory included.
    for setting in [previews, production].into_iter().flatten() {
        weft_domain::FreezeAfter::parse(setting).map_err(weft_application::ProjectError::from)?;
    }
    if let Some(branch) = &input.production_branch {
        weft_domain::check_branch(branch.trim()).map_err(weft_application::ProjectError::from)?;
    }
    let toggles = deploy_toggles(&input)?;
    let uptime = uptime_prefs(&input)?;
    let build = input.build_changes();
    let mut checked = weft_domain::ProjectBuild::default();
    for (setting, value) in &build {
        checked.set(*setting, value).map_err(weft_application::ProjectError::from)?;
    }
    let mut project = match &input.root_directory {
        Some(root) => projects.set_root(&team, &name, root).await?,
        None => projects.get(&team, &name).await?,
    };
    if let Some(branch) = &input.production_branch {
        project = projects.set_production_branch(&team, &name, branch).await?;
    }
    if previews.is_some() || production.is_some() {
        project = projects.set_freeze(&team, &name, previews, production).await?;
    }
    if !build.is_empty() {
        project = projects.set_build(&team, &name, &build).await?;
    }
    project = apply_deploy_toggles(&projects, &team, &name, project, toggles).await?;
    project = apply_uptime_prefs(&projects, &team, &name, project, uptime).await?;
    Ok(Json(one(&state, project, &caller).await?))
}

struct DeployToggles {
    branch_previews: Option<bool>,
    auto_deploy: Option<bool>,
    worker_only: Option<bool>,
}

fn deploy_toggles(input: &UpdateProject) -> Result<DeployToggles, Failure> {
    Ok(DeployToggles {
        branch_previews: on_or_off_field(
            input.branch_previews_enabled.as_deref(),
            "branch_previews_enabled",
        )?,
        auto_deploy: on_or_off_field(input.auto_deploy.as_deref(), "auto_deploy")?,
        worker_only: on_or_off_field(input.worker_only.as_deref(), "worker_only")?,
    })
}

async fn apply_deploy_toggles<S, I, C>(
    projects: &weft_application::Projects<'_, S, I, C>,
    team: &TeamId,
    name: &str,
    mut project: Project,
    toggles: DeployToggles,
) -> Result<Project, Failure>
where
    S: weft_ports::ProjectStore,
    I: weft_ports::Ids + ?Sized,
    C: weft_ports::Clock + ?Sized,
{
    if let Some(enabled) = toggles.branch_previews {
        project = projects.set_branch_previews_enabled(team, name, enabled).await?;
    }
    if let Some(enabled) = toggles.auto_deploy {
        project = projects.set_auto_deploy(team, name, enabled).await?;
    }
    if let Some(enabled) = toggles.worker_only {
        project = projects.set_worker_only(team, name, enabled).await?;
    }
    Ok(project)
}

struct UptimePrefs {
    alerts: Option<bool>,
    recovery: Option<bool>,
    delay: Option<Option<u32>>,
    pause: Option<Option<bool>>,
}

fn on_or_off_field(raw: Option<&str>, field: &str) -> Result<Option<bool>, Failure> {
    match raw {
        None => Ok(None),
        Some(state) => Ok(Some(weft_application::networks::on_or_off(state).ok_or_else(|| {
            Failure::new(ErrorCode::InvalidInput, format!("`{state}` is not on or off for {field}"))
        })?)),
    }
}

fn uptime_prefs(input: &UpdateProject) -> Result<UptimePrefs, Failure> {
    Ok(UptimePrefs {
        alerts: on_or_off_field(input.uptime_alerts_enabled.as_deref(), "uptime_alerts_enabled")?,
        recovery: on_or_off_field(input.uptime_recovery_alerts.as_deref(), "uptime_recovery_alerts")?,
        delay: match input.downtime_alert_delay_seconds.as_deref() {
            None => None,
            Some("default" | "") => Some(None),
            Some(raw) => {
                let seconds: u32 = raw.parse().map_err(|_| {
                    Failure::new(
                        ErrorCode::InvalidInput,
                        format!(
                            "`{raw}` is not a number of seconds or default for downtime_alert_delay_seconds"
                        ),
                    )
                })?;
                Some(Some(seconds))
            }
        },
        pause: match input.pause_alerts_during_deploy.as_deref() {
            None => None,
            Some("default" | "") => Some(None),
            Some(state) => Some(Some(weft_application::networks::on_or_off(state).ok_or_else(|| {
                Failure::new(
                    ErrorCode::InvalidInput,
                    format!("`{state}` is not on, off or default for pause_alerts_during_deploy"),
                )
            })?)),
        },
    })
}

async fn apply_uptime_prefs<S, I, C>(
    projects: &weft_application::Projects<'_, S, I, C>,
    team: &TeamId,
    name: &str,
    mut project: Project,
    prefs: UptimePrefs,
) -> Result<Project, Failure>
where
    S: weft_ports::ProjectStore,
    I: weft_ports::Ids + ?Sized,
    C: weft_ports::Clock + ?Sized,
{
    if let Some(enabled) = prefs.alerts {
        project = projects.set_uptime_alerts_enabled(team, name, enabled).await?;
    }
    if let Some(enabled) = prefs.recovery {
        project = projects.set_uptime_recovery_alerts(team, name, enabled).await?;
    }
    if let Some(seconds) = prefs.delay {
        project = projects.set_downtime_alert_delay_seconds(team, name, seconds).await?;
    }
    if let Some(pause) = prefs.pause {
        project = projects.set_pause_alerts_during_deploy(team, name, pause).await?;
    }
    Ok(project)
}

/// `project`'s view, with where it stands.
pub(super) async fn one<S: Stores>(
    state: &AppState<S>,
    project: Project,
    caller: &Caller,
) -> Result<ProjectView, Failure> {
    let projects = std::slice::from_ref(&project);
    let stands = stands(state, projects).await?;
    let newest = stands.iter().filter_map(|stands| stands.newest.as_ref());
    let waits = super::waits::of(state, &project.team, caller, newest).await?;
    let mut views = standing(state, projects, stands, waits).await?;
    Ok(views
        .pop()
        .unwrap_or_else(|| ProjectView::of(&project, &state.domains.platform, state.freeze_previews_after)))
}

async fn stands<S: Stores>(state: &AppState<S>, projects: &[Project]) -> Result<Vec<Standing>, Failure> {
    let ids: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).collect();
    Ok(state.deployments().standing(&ids).await?)
}

/// The views of `projects`, one team's, each with where it `stands`: the deployment production serves, and the newest
/// when it is another (a build under way, one that failed, a preview), with why it `waits`. What it reads, it reads once
/// for all of them.
async fn standing<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    stands: Vec<Standing>,
    mut waits: BTreeMap<RevisionId, String>,
) -> Result<Vec<ProjectView>, Failure> {
    let ids: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).collect();
    let down: BTreeMap<ProjectId, Takedown> = state
        .reports
        .taken_down_of(&ids)
        .await
        .map_err(AbuseError::from)?
        .into_iter()
        .map(|t| (t.project.clone(), t))
        .collect();
    let verified = super::canonical::last_known_domains(state, projects).await?;
    let mut views = Vec::with_capacity(projects.len());
    for (project, stands) in projects.iter().zip(stands) {
        let serving = stands.production.as_ref().map(|r| r.id.clone());
        let mut view = ProjectView::of(project, &state.domains.platform, state.freeze_previews_after);
        view.production =
            stands.production.as_ref().map(|r| DeploymentView::of(project, r, true, &state.domains));
        if let Some(newest) = stands.newest.filter(|r| Some(&r.id) != serving.as_ref()) {
            let mut shown = DeploymentView::of(project, &newest, false, &state.domains);
            shown.waits = waits.remove(&newest.id);
            view.newest = Some(shown);
        }
        view.taken_down =
            down.get(&project.id).map(|t| TakedownView::of(t, project.name.as_str(), project.team.as_str()));
        if let Some(domain) = verified.get(&project.id) {
            view.serve_at(domain);
        }
        views.push(view);
    }
    Ok(views)
}

/// `projects.delete` (decision 0193): the project and everything kept for it here go, in one transaction on Postgres.
/// Its servers stop its apps and get their memory back as they next read their routing table, which no longer has it.
pub(super) async fn delete<S: Stores + crate::project_deletion::DeleteProject>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Json<ProjectDeleted>, Failure> {
    // Guarded as production's, as every operation on a project's path is; but deleting takes production itself, so
    // only a person or the operator does it, never an agent token that reaches production (decision 0193).
    if !matches!(caller, Caller::Operator | Caller::Member(_)) {
        return Err(Failure::new(
            ErrorCode::Forbidden,
            "only a person or the operator deletes a project, never an agent token or an app's key"
                .to_owned(),
        ));
    }
    let project = state.projects().get(&team, &name).await?;
    // Deleted, an app taken down for phishing would be made again in a minute with nothing against it.
    if let Some(why) = weft_application::takedown_refusal(&*state.reports, &project).await? {
        let again = "It can be deleted once the operator has put it back.";
        return Err(Failure::new(ErrorCode::Forbidden, format!("{why} {again}")));
    }
    let done = S::delete_project(&state, &team, &project.name).await.map_err(|e| {
        Failure::new(ErrorCode::Unavailable, format!("projects are unavailable right now: {e}"))
    })?;
    let domains = match done {
        Deletion::Gone { domains } => domains,
        Deletion::NoProject => return Err(weft_application::ProjectError::NotFound(name).into()),
        Deletion::TakenDown => {
            return Err(Failure::new(
                ErrorCode::Conflict,
                format!("{} was taken down as you deleted it: look at the project for why", project.name),
            ));
        }
    };
    if let Some(checks) = &state.domain_checks {
        checks.forget(&domains);
    }
    // Whatever a bucket that does not answer keeps, the uploads' sweep removes.
    let _ = tokio::time::timeout(BUCKET_ANSWERS_WITHIN, take_uploads_out(&state, &team, &project.id)).await;
    Ok(Json(ProjectDeleted { name: project.name.to_string(), domains }))
}

/// How long the answer to a deletion waits on the team's bucket.
const BUCKET_ANSWERS_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// The folders sent to the team's bucket to deploy the project go with it.
async fn take_uploads_out<S: Stores>(state: &AppState<S>, team: &TeamId, project: &ProjectId) {
    if let Ok(Some(bucket)) = state.storage(team).open(&state.buckets).await {
        let _ = state.uploads().empty(team, project, &bucket).await;
    }
}
