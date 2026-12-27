//! Less memory set aside for an app once the deploy that needs less is live (decision 0257): `Settle` in
//! `specs/tla/AppMemory.tla`. The step is taken as a deploy goes live. A move that held room just then, a store that
//! failed, or production pointed at that deploy again later leaves it to the moves loop, which looks at every pass for
//! the apps still owed it (`AppMemoryMC.must-fail-once.cfg`).
//!
//! Which deploy is live is read before the store's step and not in it: a rollback between the two ends as one just after
//! it would.

use std::collections::BTreeSet;

use weft_domain::{AppSay, EnvTarget, Job, RevisionStatus, TeamId};
use weft_ports::{
    DeploymentStore, DeploymentStoreError, FigureStore, ProjectStore, ProjectStoreError, ServerStoreError,
};

use crate::placing::app_of;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FigureError {
    #[error("{0}")]
    Servers(#[from] ServerStoreError),
    #[error("{0}")]
    Deployments(#[from] DeploymentStoreError),
    #[error("{0}")]
    Projects(#[from] ProjectStoreError),
}

/// What a pass over the apps of every team that are owed a smaller figure needs.
#[derive(Debug)]
pub struct FiguresOwed<'a, S: ?Sized, D: ?Sized, P: ?Sized> {
    pub servers: &'a S,
    pub deployments: &'a D,
    pub projects: &'a P,
}

impl<S, D, P> FiguresOwed<'_, S, D, P>
where
    S: FigureStore + ?Sized,
    D: DeploymentStore + ?Sized,
    P: ProjectStore + ?Sized,
{
    /// Takes the step for each app that is owed it and whose deploy with the say is live, and says whose apps changed.
    /// One app that cannot be judged now holds up no other: the next pass finds it again.
    pub async fn settle(&self) -> Result<BTreeSet<TeamId>, FigureError> {
        let mut changed = BTreeSet::new();
        for app in self.servers.figures_owed().await? {
            match self.settle_one(&app).await {
                Ok(team) => changed.extend(team),
                Err(error) => {
                    let (project, environment) = (&app.project, app.environment.as_str());
                    tracing::warn!(%project, environment, %error, "its memory is set aside at the next pass");
                }
            }
        }
        Ok(changed)
    }

    /// The team is read before the step: one that was not told of the change would not be found again.
    async fn settle_one(&self, app: &AppSay) -> Result<Option<TeamId>, FigureError> {
        if !is_live(self.deployments, app).await? {
            return Ok(None);
        }
        let Some(project) = self.projects.by_id(&app.project).await? else { return Ok(None) };
        let changed = self.servers.settle_memory(&app.project, app.environment, &app.say.deploy).await?;
        Ok(changed.then_some(project.team))
    }
}

/// Takes the step for the app of `job`, a deploy that just ended ready. A failure fails nothing of the deploy: the moves
/// loop does the rest. For an app nobody has the say over it is one read.
pub(crate) async fn went_live<S, D>(servers: &S, deployments: &D, job: &Job)
where
    S: FigureStore + ?Sized,
    D: DeploymentStore + ?Sized,
{
    if let Err(error) = settle_for(servers, deployments, job).await {
        let deploy = job.kind.revision();
        tracing::warn!(%deploy, %error, "its app's memory is set aside by the moves loop");
    }
}

async fn settle_for<S, D>(servers: &S, deployments: &D, job: &Job) -> Result<(), FigureError>
where
    S: FigureStore + ?Sized,
    D: DeploymentStore + ?Sized,
{
    let (project, environment) = app_of(job);
    let says = servers.says_of(std::slice::from_ref(&project)).await?;
    let decides = |app: &&AppSay| app.environment == environment && app.say.deploy == *job.kind.revision();
    let Some(app) = says.iter().find(decides) else { return Ok(()) };
    if is_live(deployments, app).await? {
        let settled = servers.settle_memory(&project, environment, &app.say.deploy).await?;
        if !settled {
            // Already settled under another look: the say still stands.
        }
    }
    Ok(())
}

/// Whether the deploy with the say is live: production points at it, or it is a preview that is ready.
async fn is_live<D: DeploymentStore + ?Sized>(
    deployments: &D,
    app: &AppSay,
) -> Result<bool, DeploymentStoreError> {
    let deploy = &app.say.deploy;
    Ok(match app.environment {
        EnvTarget::Production => deployments.alias(&app.project).await?.current() == Some(deploy),
        EnvTarget::Preview => {
            let found = deployments.revision(&app.project, deploy).await?;
            found.is_some_and(|revision| revision.status == RevisionStatus::Ready)
        }
    })
}

#[cfg(test)]
#[path = "figures_owed_tests.rs"]
mod tests;
