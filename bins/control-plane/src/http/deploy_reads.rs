//! What a deploy goes by and is answered with: the two reads of the project's page (`Page::read`), side by side, before
//! anything of it is made.

use weft_application::ReadToDeploy;
use weft_domain::{Job, Project, TeamId};

use super::super::failure::Failure;
use super::super::{canonical, project_list};
use super::Page;
use crate::state::{AppState, Stores};

impl Page {
    /// `team`'s project called `name`, to deploy, with its page. Without one where that cannot be read whole: what a deploy
    /// goes by is read table by table then, as it comes to it, and what only its answer shows keeps nobody from deploying.
    pub(super) async fn to_deploy_by<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        name: &str,
    ) -> Result<(Project, Option<Self>), Failure> {
        let unread = match Self::read(state, team, name).await {
            Ok(whole) => return Ok((whole.project.clone(), Some(whole))),
            Err(error) => error,
        };
        let project = state.projects().get(team, name).await?;
        tracing::warn!(
            %team,
            project = %project.id,
            error = unread.message(),
            "could not read at once all that a deploy goes by, so it is read table by table"
        );
        Ok((project, None))
    }

    /// What a deploy goes by.
    pub(super) fn to_deploy(&self) -> ReadToDeploy<'_> {
        let its = |job: &&Job| job.kind.is_asked_for() && job.kind.app().0 == &self.project.id;
        let open = self.read.waiting.iter().chain(&self.read.leased).filter(its).count();
        ReadToDeploy { made: &self.own.revisions, open }
    }

    /// Production's verified custom domain, if it has one, looked at now.
    pub(super) async fn verified_domain<S: Stores>(&self, state: &AppState<S>) -> Option<String> {
        let (domains, reached) = (&self.read.domains, project_list::reached(&self.read));
        canonical::verified_among(state, &self.project, domains, &reached, self.now).await
    }
}
