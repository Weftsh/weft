//! A build that finished goes live, unless its project was stopped since it was asked for (`Ends` in
//! `specs/tla/ProjectStop.tla`): as Postgres does it, held to the same by `weft_testkit::deployment_store_live`.

use weft_domain::{
    PassedByStop, ProductionAlias, ProjectId, Revision, RevisionId, RevisionStatus, without_nul,
};
use weft_ports::DeploymentStoreError;

use crate::deployments::Data;
use crate::{MemoryDeployments, MemoryProjects, lock};

fn unknown(revision: &RevisionId) -> DeploymentStoreError {
    DeploymentStoreError::UnknownRevision(revision.clone())
}

impl Data {
    /// The project's deployment `revision`, to be changed.
    pub(crate) fn found(
        &mut self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<&mut Revision, DeploymentStoreError> {
        let mut all = self.revisions.get_mut(project).into_iter().flatten();
        all.find(|r| &r.id == revision).ok_or_else(|| unknown(revision))
    }

    pub(crate) fn make_ready(&mut self, built: &Revision) -> Result<(), DeploymentStoreError> {
        let found = self.found(&built.project, &built.id)?;
        found.status = RevisionStatus::Ready;
        found.failure = None;
        found.warnings = built.warnings.iter().cloned().map(without_nul).collect();
        found.commit = found.commit.take().or_else(|| built.commit.clone());
        let message = || built.commit_message.clone().map(without_nul);
        found.commit_message = found.commit_message.take().or_else(message);
        Ok(())
    }

    pub(crate) fn move_alias(
        &mut self,
        project: &ProjectId,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> Result<(), DeploymentStoreError> {
        let stored = self.aliases.get(project).map_or(0, ProductionAlias::version);
        if stored != read_at {
            return Err(DeploymentStoreError::Conflict);
        }
        self.aliases.insert(project.clone(), alias.clone());
        Ok(())
    }

    pub(crate) fn pass_over(
        &mut self,
        built: &Revision,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> Result<(), DeploymentStoreError> {
        self.found(&built.project, &built.id)?;
        self.move_alias(&built.project, alias, read_at)?;
        self.found(&built.project, &built.id)?.warnings =
            built.warnings.iter().cloned().map(without_nul).collect();
        Ok(())
    }
}

impl MemoryDeployments {
    /// Deployments of `projects`, whose stops a build that finished is compared with. Those of `default` know of no
    /// project, and compare it with none.
    pub fn beside(projects: &MemoryProjects) -> Self {
        let mut deployments = Self::default();
        deployments.4 = Some(projects.clone());
        deployments
    }

    /// Does `write` for `built` if a stop of its project lets it go live. The projects are held until it is done, as
    /// Postgres holds the project's row: no stop comes in between.
    pub(crate) fn unless_stopped(
        &self,
        built: &Revision,
        write: impl FnOnce(&mut Data) -> Result<(), DeploymentStoreError>,
    ) -> Result<Result<(), PassedByStop>, DeploymentStoreError> {
        self.written()?;
        let projects = self.4.as_ref().map(|projects| lock(&projects.0));
        if let Some(projects) = &projects {
            let project = projects.values().find(|project| project.id == built.project);
            if let Err(why) = project.ok_or_else(|| unknown(&built.id))?.lets_go_live(built) {
                return Ok(Err(why));
            }
        }
        write(&mut lock(&self.0)).map(Ok)
    }

    /// Forgets the project's revisions and what production serves, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        let mut data = lock(&self.0);
        if let Some(revisions) = data.revisions.remove(project) {
            for revision in revisions {
                data.keys.remove(&revision.id);
            }
        }
        data.aliases.remove(project);
        data.waiting.retain(|(of, _), _| of != project);
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::{Project, Timestamp};
    use weft_testkit::{block_on, deployment_store_live};

    use super::*;

    macro_rules! holds_to {
        ($($case:ident),+ $(,)?) => {$(
            #[test]
            fn $case() {
                let projects = MemoryProjects::default();
                let deployments = MemoryDeployments::beside(&projects);
                let stop = async |shop: &Project| {
                    projects.stop_project(&shop.team, &shop.name, "ana", Timestamp::from_millis(9), [].into())
                };
                block_on(deployment_store_live::$case(&projects, &deployments, stop));
            }
        )+};
    }

    holds_to!(
        writes_of_a_stopped_project_only_the_deploy_that_starts_it,
        writes_of_a_project_that_runs_again_what_was_asked_for_since_its_last_stop,
        leaves_production_where_it_is_when_a_stop_comes_between_the_two_writes,
        passes_over_a_build_and_says_why_or_neither,
        goes_live_only_over_the_alias_that_was_read,
        knows_no_deployment_of_a_project_that_is_gone,
    );
}
