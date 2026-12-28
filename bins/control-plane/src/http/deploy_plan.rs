//! `deployments.create` with `dry_run`: what a deploy would do.

use std::sync::atomic::Ordering;

use weft_application::{ShortApp, WhereTo, pinned_productions};
use weft_contracts::{DeployPlan, url_of};
use weft_domain::{EnvTarget, NoPlacement, Project};
use weft_ports::Clock;

use super::agent::unavailable;
use super::failure::Failure;
use super::waits_memory::said;
use super::waits_new_server::{Asked, new_server};
use crate::state::{AppState, Stores};

/// What a deploy would do: the same checks, and nothing queued or placed.
pub(super) async fn plan<S: Stores>(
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
    let waits = match (&plan.server, &plan.short) {
        (Ok(_), _) => None,
        (Err(_), Some(short)) => Some(waits_for_memory(state, project, &plan.to, short).await?),
        (Err(why), None) => Some(goes_nowhere(state, project, &plan.to, (plan.environment, why)).await?),
    };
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
        server: plan.server.ok().map(|server| server.to_string()),
        waits,
    })
}

/// What a deploy of `project` made now would say while `short`, its app, has too little memory where it runs. A project
/// that is taken down was refused before.
async fn waits_for_memory<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    to: &WhereTo,
    short: &ShortApp,
) -> Result<String, Failure> {
    let published = state.names_published.load(Ordering::Relaxed);
    let ids = std::slice::from_ref(&project.id);
    let pinned = pinned_productions(&*state.custom_domains, ids, published).await.map_err(unavailable)?;
    let short = std::slice::from_ref(short);
    let now = state.clock.now();
    let new = new_server(state, &project.team, to, Asked::TheProviderToo).await?;
    let said = said(state, &project.team, (to, short, new), (&pinned, &[]), now).await?;
    Ok(said.into_values().collect())
}

/// What a deploy of `project` made now would say, `why` no server can take its app of this environment. How large one is
/// that Weft would add is asked only where the app waits for memory.
async fn goes_nowhere<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    to: &WhereTo,
    (environment, why): (EnvTarget, &NoPlacement),
) -> Result<String, Failure> {
    let new = if why.for_want_of_memory() {
        new_server(state, &project.team, to, Asked::TheProviderToo).await?
    } else {
        None
    };
    Ok(to.nowhere_in_words(&(project.id.clone(), environment), why, new))
}
