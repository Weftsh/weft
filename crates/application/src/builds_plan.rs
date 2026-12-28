//! What a deploy would do (`--dry-run`), with nothing queued and nothing placed.

use weft_domain::{EnvTarget, NoPlacement, Project, RevisionId, ServerId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::deployments::{DeployError, check};
use crate::free_gate::PlanGate;
use crate::memory_answers::ShortApp;
use crate::placing::{WhereTo, ids_of};

#[derive(Debug)]
pub struct DeployPlan {
    pub environment: EnvTarget,
    /// What production serves now, which a ready build of the production branch replaces.
    pub replaces: Option<RevisionId>,
    /// The server that would build and serve it, or why it would wait for one.
    pub server: Result<ServerId, NoPlacement>,
    /// The app, where it would wait because its server has too little memory for it.
    pub short: Option<ShortApp>,
    /// Where the team's deploys go, by which all of this was said.
    pub to: WhereTo,
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// What `deploy` would do, refused for whatever `deploy` would be refused for. `ours` are all of its team's projects,
    /// whose apps take room on its servers and whose jobs say which of them are at work.
    pub async fn plan(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<&str>,
        ours: &[Project],
    ) -> Result<DeployPlan, BuildError> {
        check(branch, commit).map_err(DeployError::from)?;
        let environment = project.environment_for(branch);
        let replaces = match environment {
            EnvTarget::Production => self.deployments().list(&project.id).await?.production,
            EnvTarget::Preview => None,
        };
        let at_work = self.at_work(&ids_of(ours)).await?;
        let to = self.where_to(&project.team, ours).await?;
        let app = (project.id.clone(), environment);
        let server = self.server_now(&to, &app, &at_work).await?;
        let short = server.as_ref().err().and_then(|why| to.short_app(&app, why.clone(), None));
        Ok(DeployPlan { environment, replaces, server, short, to })
    }
}
