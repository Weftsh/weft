//! `import.vercel` (decision 0015): read the project from Vercel with the token given, plan what moves
//! (`weft_application::plan_import`), and carry the plan out through the same use cases as `weft projects`,
//! `weft env` and `weft domains`. The token is dropped when the request ends. The answer ends with the switch from
//! Vercel (decision 0098): each domain added, with its record and where DNS points it now, checked afresh.

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::{Extension, Json};
use weft_application::{NewProject, PlannedVariable, ProjectError, plan_import};
use weft_contracts::{ErrorCode, ImportReport, ImportVercel, ProjectView};
use weft_domain::allowance::Added;
use weft_domain::{BuildSetting, Caller, Project, ProjectBuild, TeamId};
use weft_ports::ImportError;

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn vercel<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    body: Result<Json<ImportVercel>, JsonRejection>,
) -> Result<Json<ImportReport>, Failure> {
    let Json(input) = body?;
    let importer = state.importer.as_ref().ok_or_else(|| {
        Failure::new(ErrorCode::Unavailable, "importing is not set up on this control plane")
    })?;
    let read = importer.read(&input.vercel_token, input.vercel_team.as_deref(), &input.vercel_project).await;
    let found = read.map_err(|error| {
        let code = match &error {
            ImportError::Refused(_) => ErrorCode::Unauthorized,
            ImportError::NotFound(_) => ErrorCode::NotFound,
            ImportError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Failure::new(code, format!("Vercel: {error}"))
    })?;
    let plan = plan_import(&found, input.name.as_deref());
    let (project, created) = match state.projects().get(&team, &plan.name).await {
        Ok(project) => (project, false),
        Err(ProjectError::NotFound(_)) => {
            let repo = plan.repo.clone().ok_or_else(|| {
                Failure::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "{} is not linked to a GitHub repository on Vercel: make the Weft project first, with `weft \
                         projects create`, then import into it by its name",
                        found.name
                    ),
                )
            })?;
            if state.open_sign_up {
                super::projects::screen_name(&plan.name)?;
            }
            let new = NewProject {
                name: plan.name.clone(),
                repo,
                root_directory: plan.root_directory.clone(),
                production_branch: None,
                dockerfile_path: None,
                node_version: None,
            };
            let projects = state.projects();
            (
                super::allowance::within(&state, &team, Added::Project, projects.create(&team, &new)).await?,
                true,
            )
        }
        Err(error) => return Err(error.into()),
    };
    let mut warnings = plan.warnings;
    let project = keep_imported_from(&state, &team, project, &plan.imported_from, &mut warnings).await;
    let (project, build) = carry_build(&state, &team, project, plan.build, &mut warnings).await;
    let variables = set_imported_variables(&state, &project, plan.variables, &mut warnings).await;
    let mut added = Vec::new();
    for domain in plan.domains {
        match state.custom_domains().add(&project, &domain).await {
            Ok(domain) => added.push(domain),
            Err(error) => warnings.push(format!("{domain}: not added: {error}")),
        }
    }
    let domains = added.iter().map(ToString::to_string).collect();
    // What is done is done: a read that fails here leaves the switch to `weft domains list`, and says so.
    let switch =
        super::domains::with_records(&state, &project, added, true).await.unwrap_or_else(|failure| {
            warnings.push(format!(
                "where each domain points now: not read ({}): see `weft domains list`",
                failure.message()
            ));
            Vec::new()
        });
    let fallback = ProjectView::of(&project, &state.domains.platform, state.freeze_previews_after);
    let shown = super::project_list::one(&state, &team, project.name.as_str(), &caller).await;
    let project = shown.unwrap_or(fallback);
    Ok(Json(ImportReport { project, created, variables, domains, build, not_carried_over: warnings, switch }))
}

/// Keeps the id the project had on Vercel, by which a `vercel.json` written there names it among its related
/// projects (decision 0167): the project as it is then, or as it was and a line saying why.
async fn keep_imported_from<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: Project,
    vercel: &str,
    warnings: &mut Vec<String>,
) -> Project {
    match state.projects().set_imported_from(team, project.name.as_str(), vercel).await {
        Ok(project) => project,
        Err(error) => {
            warnings.push(format!("its id on Vercel, which related projects name it by: not kept: {error}"));
            project
        }
    }
}

async fn set_imported_variables<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    variables: Vec<PlannedVariable>,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let mut set = Vec::new();
    for variable in variables {
        match state
            .env_vars()
            .set(&project.id, &variable.name, &variable.value, &variable.targets, false)
            .await
        {
            Ok(_) => set.push(variable.name),
            Err(error) => warnings.push(format!("{}: not set: {error}", variable.name)),
        }
    }
    set
}

/// Makes the build settings made on Vercel's dashboard the project's own (decision 0098): the project as it is
/// then, and the settings carried, or none and a line saying why.
async fn carry_build<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: Project,
    build: ProjectBuild,
    warnings: &mut Vec<String>,
) -> (Project, ProjectBuild) {
    if build.is_empty() {
        return (project, build);
    }
    let changes: Vec<(BuildSetting, &str)> =
        BuildSetting::ALL.into_iter().filter_map(|setting| Some((setting, build.get(setting)?))).collect();
    match state.projects().set_build(team, project.name.as_str(), &changes).await {
        Ok(project) => (project, build),
        Err(error) => {
            warnings.push(format!("the build settings made on Vercel's dashboard: not set: {error}"));
            (project, ProjectBuild::default())
        }
    }
}
