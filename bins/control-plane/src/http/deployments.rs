//! `deployments.create`, `deployments.list`, `deployments.promote`, `projects.rollback`.

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use weft_adapter_postgres::{ProjectDeployments, ProjectList};
use weft_application::{Moved, ProjectError, ReadToMove};
use weft_contracts::{
    DeployPlan, DeploymentView, ErrorCode, MovingOverView, RunsOnView, StartDeploy, url_of,
};
use weft_domain::{
    Awake, Caller, EnvTarget, Placement, Project, ProjectId, ProjectSlug, Revision, RevisionId, ServerApps,
    ServerId, Spread, SpreadPhase, TeamId, Timestamp,
};
use weft_ports::{AbuseStore, Clock, DeploymentStore, ServerStore};

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use super::project_list;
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
        serde_json::from_slice(&body)
            .map_err(|e| Failure::new(ErrorCode::InvalidInput, format!("invalid deploy request: {e}")))?
    };
    let (project, page) = Page::to_deploy_by(&state, &team, &name).await?;
    match &page {
        Some(page) => page.refuse_taken_down()?,
        None => super::abuse::refuse_taken_down(&state, &project).await?,
    }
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
    let builds = state.builds();
    let revision = match (&input.upload, &page) {
        (Some(upload), _) => writing(super::uploads::deploy(&state, &project, &branch, upload)).await?,
        (None, Some(page)) => {
            writing(builds.deploy_from(&project, &branch, input.commit, page.to_deploy())).await?.0
        }
        (None, None) => writing(builds.deploy(&project, &branch, input.commit)).await?.0,
    };
    let mut view = DeploymentView::of(&project, &revision, false, &state.domains);
    // A deploy of the production branch is production's once ready: say where production is served, at its name on
    // the platform's domain where its own cannot be read now.
    if branch == project.production_branch {
        let domain = match &page {
            Some(page) => page.verified_domain(&state).await,
            None => super::canonical::verified_domain(&state, &project).await.unwrap_or_default(),
        };
        if let Some(domain) = domain {
            view.url = format!("https://{domain}");
        }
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
    let ours = state.projects().list(&project.team).await?;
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
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Json<Vec<DeploymentView>>, Failure> {
    let page = Page::read(&state, &team, &name).await?;
    let revisions = page.own.revisions.iter();
    let waits = project_list::waits(&state, &page.read, &caller, revisions, page.now).await?;
    Ok(Json(page.views(&state, waits).await))
}

pub(super) async fn promote<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
) -> Result<Json<DeploymentView>, Failure> {
    let page = Page::to_move_by(&state, &team, &name).await?;
    let id = RevisionId::parse(&id).map_err(|_| unknown(&id))?;
    let read = page.to_move();
    let found = state.deployments().promotable(&page.project.id, &id, read.stood).await?;
    if found.environment == EnvTarget::Preview {
        return promote_preview(&state, &page, &found).await;
    }
    let moved = writing(state.builds().promote_from(read, &found)).await?;
    Ok(live(&state, page, moved).await)
}

/// Promoting a preview is a new build (decision 0248), refused as any is.
async fn promote_preview<S: Stores>(
    state: &AppState<S>,
    page: &Page,
    preview: &Revision,
) -> Result<Json<DeploymentView>, Failure> {
    let project = &page.project;
    page.refuse_taken_down()?;
    state.may_build(&project.team).await?;
    let stood = page.to_move().stood;
    let build = writing(state.builds().promote_preview(project, preview, stood)).await?;
    Ok(Json(DeploymentView::of(project, &build, false, &state.domains)))
}

pub(super) async fn rollback<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<DeploymentView>, Failure> {
    let page = Page::to_move_by(&state, &team, &name).await?;
    let moved = writing(state.builds().rollback_from(page.to_move())).await?;
    Ok(live(&state, page, moved).await)
}

/// The deployment production points at now that it `moved`, and whether its server serves it yet: by the `page` as it was
/// read before, with the alias as it was written. Read again only where somebody else moved production in between. It has
/// moved, so an answer there is: where that cannot be read, by what was (decision 0031).
async fn live<S: Stores>(state: &AppState<S>, mut page: Page, moved: Moved) -> Json<DeploymentView> {
    let rolled_back = moved.alias.rolled_back();
    page.own.alias = moved.alias;
    page.read.placements.extend(moved.placed);
    for stands in page.read.stands.iter_mut().filter(|stands| stands.project == page.project.id) {
        stands.production = Some(moved.revision.clone());
    }
    if moved.in_between {
        let (team, name) = (&page.project.team, page.project.name.as_str());
        match Page::read(state, team, name).await {
            Ok(again) => page = again,
            Err(error) => tracing::warn!(
                %team,
                project = %page.project.id,
                error = error.message(),
                "could not read production again after somebody else moved it too, so the answer is as before"
            ),
        }
    }
    // Production is ready, so it waits for no server.
    let all = page.views(state, BTreeMap::new()).await;
    let mut view = all.into_iter().find(|d| d.production).unwrap_or_else(|| {
        let mut view = DeploymentView::of(&page.project, &moved.revision, true, &state.domains);
        view.rolled_back = rolled_back;
        view
    });
    super::standing_in::pointed(&page.read.placements, &page.own.words, &moved.revision, &mut view);
    Json(view)
}

/// All that the deployments of one project are shown by, read at `now`.
struct Page {
    now: Timestamp,
    project: Project,
    /// The list of the team's projects.
    read: ProjectList,
    /// The project's own, with those of the servers' words that are fresh.
    own: ProjectDeployments,
}

impl Page {
    /// That of `team`'s project called `name`.
    async fn read<S: Stores>(state: &AppState<S>, team: &TeamId, name: &str) -> Result<Self, Failure> {
        let slug = ProjectSlug::parse(name).map_err(|_| ProjectError::NotFound(name.to_owned()))?;
        let now = state.clock.now();
        let (words_since, writes_since) = (super::app_states::since(now), super::disk::since(now));
        // Asked at once: neither waits for the other.
        let (read, own) = tokio::join!(
            S::project_list(state, team, now),
            S::project_deployments(state, team, &slug, words_since, writes_since)
        );
        let read = read.map_err(unavailable)?;
        let project = project_list::named(state, team, &read, name).await?.clone();
        let mut own = own.map_err(unavailable)?;
        own.words = super::app_states::fresh_among(own.words, &read.servers, now);
        Ok(Self { now, project, read, own })
    }

    /// The same for a promote or a rollback, which go by little of it: where the whole cannot be read, that little alone,
    /// table by table. What only its answer shows does not keep production where it is (decision 0031).
    async fn to_move_by<S: Stores>(state: &AppState<S>, team: &TeamId, name: &str) -> Result<Self, Failure> {
        let unread = match Self::read(state, team, name).await {
            Ok(whole) => return Ok(whole),
            Err(error) => error,
        };
        let project = state.projects().get(team, name).await?;
        tracing::warn!(
            %team,
            project = %project.id,
            error = unread.message(),
            "could not read all that a move of production shows, so it goes by the little it needs"
        );
        let its = std::slice::from_ref(&project.id);
        let read = ProjectList {
            projects: state.projects().list(team).await?,
            takedowns: state.reports.taken_down_of(its).await.map_err(unavailable)?,
            placements: state.servers.placements_of(its).await.map_err(unavailable)?,
            ..ProjectList::default()
        };
        let (alias, revisions) = state.deployments.history(&project.id).await.map_err(unavailable)?;
        // By these the answer says whether production's server serves it yet.
        let words = super::app_states::fresh(state, team).await.unwrap_or_else(|error| {
            tracing::warn!(
                %team,
                project = %project.id,
                error = error.message(),
                "could not read what the servers say they serve, so a move of production answers without it"
            );
            Vec::new()
        });
        let own = ProjectDeployments { revisions, alias, words, ..ProjectDeployments::default() };
        Ok(Self { now: state.clock.now(), project, read, own })
    }

    /// Refuses to build a project that is taken down, saying why and by whom (decision 0089).
    fn refuse_taken_down(&self) -> Result<(), Failure> {
        let project = &self.project;
        let down = self.read.takedowns.iter().find(|takedown| takedown.project == project.id);
        down.map_or(Ok(()), |down| {
            Err(Failure::new(ErrorCode::Forbidden, down.refusal(project.name.as_str())))
        })
    }

    /// What a promote or a rollback goes by.
    fn to_move(&self) -> ReadToMove<'_> {
        let its = |p: &Placement| p.project == self.project.id && p.environment == EnvTarget::Production;
        ReadToMove {
            ours: &self.read.projects,
            project: &self.project,
            placed: self.read.placements.iter().any(its),
            stood: (&self.own.alias, &self.own.revisions),
        }
    }

    /// Every deployment, the newest first, with why it `waits` where it does.
    async fn views<S: Stores>(
        &self,
        state: &AppState<S>,
        mut waits: BTreeMap<RevisionId, String>,
    ) -> Vec<DeploymentView> {
        let Self { now, project, read, own } = self;
        let ProjectDeployments { revisions, alias, writes, waiting, words } = own;
        let mut apps = super::app_states::apps_of(words, &project.id, *now);
        let going = weft_domain::going(waiting, revisions, alias.current(), &project.production_branch);
        let mut views = Vec::with_capacity(revisions.len());
        // The newest first, as `go_live_if_newest` judges it.
        let mut newer = true;
        for r in revisions {
            let production = alias.current() == Some(&r.id);
            newer &= !alias.ends_newer(&r.id);
            let mut view = DeploymentView::of(project, r, production, &state.domains);
            view.going_live = r.going_live(alias, newer);
            view.rolled_back = production && alias.rolled_back();
            view.goes_at = going.get(&r.id).map(|due| due.as_millis());
            view.waits = waits.remove(&r.id);
            view.refresh_timeline(*now);
            view.disk_writes = writes.get(r.id.as_str()).filter(|w| !w.is_empty()).cloned();
            view.app = apps.remove(r.id.as_str());
            if production {
                view.runs_on = runs_on(read, &project.id, &r.id, words);
                let behind = MovingOverView::all(words, &project.id, r.id.as_str());
                (view.moving_over, view.also_moving_over) =
                    super::standing_in::of_production(behind, &view.runs_on);
            }
            views.push(view);
        }
        let known = project_list::last_known(state, read, std::slice::from_ref(project), *now).await;
        if let Some(domain) = known.get(&project.id) {
            for view in &mut views {
                view.serve_at(domain);
            }
        }
        views
    }
}

/// The servers `project`'s production runs on while it is spread across them (decision 0178): its home, then each
/// spread starting, serving or leaving, oldest first. None while it runs on its home alone. A serving spread whose
/// server says it does not run `live` yet (a deploy's build not fetched or made there) is `sending on`, as its router
/// sends that revision's visitors on to a server running it, or `catching up` where it says it serves the one before.
fn runs_on(
    read: &ProjectList,
    project: &ProjectId,
    live: &RevisionId,
    words: &[ServerApps],
) -> Vec<RunsOnView> {
    let mut spreads: Vec<&Spread> =
        read.spreads.iter().filter(|s| s.project == *project && s.phase.runs()).collect();
    if spreads.is_empty() {
        return Vec::new();
    }
    let home = |p: &&Placement| p.project == *project && p.environment == EnvTarget::Production;
    let Some(home) = read.placements.iter().find(home) else { return Vec::new() };
    spreads.sort_by_key(|s| s.made_at);
    let home = RunsOnView { server: home.server.to_string(), runs_as: "home".to_owned() };
    let spread = spreads.into_iter().map(|s| {
        let runs_as = match s.phase {
            SpreadPhase::Serving if stands_in(words, &s.server, project, live) => "catching up",
            SpreadPhase::Serving if !runs_live(words, &s.server, project, live) => "sending on",
            phase => phase.as_str(),
        };
        RunsOnView { server: s.server.to_string(), runs_as: runs_as.to_owned() }
    });
    std::iter::once(home).chain(spread).collect()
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

fn unknown(id: &str) -> Failure {
    Failure::new(ErrorCode::NotFound, format!("no deployment {id} in this project"))
}

#[path = "deploy_reads.rs"]
mod deploy_reads;
#[cfg(test)]
#[path = "promote_answer_tests.rs"]
mod promote_answer_tests;
