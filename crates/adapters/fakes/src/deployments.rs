use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use weft_domain::{
    ProductionAlias, ProjectId, Removed, Revision, RevisionId, RevisionStatus, Running, SmokeTest, Timestamp,
    WaitingRemoval, without_nul,
};
use weft_ports::{DeploymentStore, DeploymentStoreError, Named, Routed, Standing};

use crate::lock;

#[derive(Debug, Default)]
pub(crate) struct Data {
    /// What happens just before it is next said which revisions were removed (`as_removed_is_read`).
    happens: Option<fn(&MemoryDeployments)>,
    /// Per project, oldest first.
    pub(crate) revisions: BTreeMap<ProjectId, Vec<Revision>>,
    pub(crate) aliases: BTreeMap<ProjectId, ProductionAlias>,
    /// The key each revision's app was given (`crate::keyed`).
    pub(crate) keys: BTreeMap<RevisionId, weft_ports::KeyId>,
    /// The removal that waits for each deleted branch: the newest deployment it takes, and when (`crate::deleted_branches`).
    pub(crate) waiting: BTreeMap<(ProjectId, String), WaitingRemoval>,
    /// The first pass over the bucket for each deployment that is gone, and whether the last was (`crate::bucket_passes`).
    pub(crate) passes: BTreeMap<RevisionId, (Timestamp, bool)>,
    /// The deployments whose own row does not read back, and the projects whose alias does not.
    unreadable: (BTreeSet<RevisionId>, BTreeSet<ProjectId>),
    /// The projects of whose revisions the key does not read back (`crate::keyed`).
    pub(crate) unread_keys: BTreeSet<ProjectId>,
    /// Whether no deployment and no alias is answered for (`fail_reads`).
    silent: bool,
}

impl Data {
    pub(crate) fn add(&mut self, revision: Revision) {
        let commit_message = revision.commit_message.map(without_nul);
        let revision = Revision { commit_message, ..revision };
        self.revisions.entry(revision.project.clone()).or_default().push(revision);
    }

    pub(crate) fn remove(
        &mut self,
        project: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: &Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        let all = self.revisions.get_mut(project).map(Vec::as_mut_slice).unwrap_or_default();
        let up_to = match newest {
            None => all.len(),
            Some(id) => all
                .iter()
                .position(|r| &r.id == id && r.branch == branch)
                .map(|found| found + 1)
                .ok_or_else(|| DeploymentStoreError::UnknownRevision(id.clone()))?,
        };
        let there = all.iter_mut().take(up_to).filter(|r| r.branch == branch);
        let mut marked = Vec::new();
        for revision in there.filter(|r| r.promoted_from.is_none() && r.removed.is_none()) {
            revision.removed = Some(removed.clone());
            marked.insert(0, revision.id.clone());
        }
        if !marked.is_empty() {
            self.aliases.entry(project.clone()).or_default().move_on();
        }
        Ok(marked)
    }
}

/// What someone else does between two reads.
#[derive(Debug)]
enum Meanwhile {
    Removed(ProjectId, String),
    Deployed(Box<Revision>),
    /// The database goes away (`fail_reads`).
    Gone,
}

/// Revisions and aliases in memory. The alias compare-and-set happens under one lock, as a transaction would.
#[derive(Debug, Default)]
pub struct MemoryDeployments(
    pub(crate) Mutex<Data>,
    /// How many writes of a build's end or of an alias until one is lost (`lose_write`); 0 when none will be.
    AtomicU32,
    /// How many times a project's revisions were read.
    crate::reads::Reads,
    /// What someone else does once so many more reads are answered (`remove_after`, `add_after`).
    Mutex<Option<(u32, Meanwhile)>>,
);

impl MemoryDeployments {
    /// The row of `revision` does not read back from now on (`true`), or does again (`false`).
    pub fn unread(&self, revision: &RevisionId, unread: bool) {
        let rows = &mut lock(&self.0).unreadable.0;
        if unread {
            rows.insert(revision.clone())
        } else {
            rows.remove(revision)
        };
    }

    /// The same of what `project`'s production serves.
    pub fn unread_alias(&self, project: &ProjectId, unread: bool) {
        let rows = &mut lock(&self.0).unreadable.1;
        if unread {
            rows.insert(project.clone())
        } else {
            rows.remove(project)
        };
    }

    /// Nothing answers a read of a deployment or an alias from now on (`true`), or it does again (`false`).
    pub fn fail_reads(&self, failing: bool) {
        lock(&self.0).silent = failing;
    }

    /// Fails as a read does of the row of `table` that is `unread`, or of any while nothing answers.
    fn reads(&self, table: &str, unread: impl Fn(&Data) -> bool) -> Result<(), DeploymentStoreError> {
        let data = lock(&self.0);
        let why = match (data.silent, unread(&data)) {
            (true, _) => "the connection was lost".to_owned(),
            (_, true) => format!("a row in `{table}` does not read back"),
            _ => return Ok(()),
        };
        Err(DeploymentStoreError::Unavailable(why))
    }

    /// `happens` as this is next asked which revisions were removed, before it answers: what others do between two reads.
    pub fn as_removed_is_read(&self, happens: fn(&Self)) {
        lock(&self.0).happens = Some(happens);
    }

    /// The `nth` write of a build's end or of an alias from now fails, writing nothing: as when Postgres goes away.
    pub fn lose_write(&self, nth: u32) {
        self.1.store(nth, Ordering::Relaxed);
    }

    /// How many times a project's revisions were read.
    pub fn times_read(&self) -> usize {
        self.2.so_far()
    }

    /// `branch`'s deployments are removed right after the `nth` read from now of an alias, a revision or all of them:
    /// between two steps of whatever reads.
    pub fn remove_after(&self, nth: u32, project: &ProjectId, branch: &str) {
        *lock(&self.3) = Some((nth, Meanwhile::Removed(project.clone(), branch.to_owned())));
    }

    /// `revision` is deployed right after the `nth` such read from now.
    pub fn add_after(&self, nth: u32, revision: Revision) {
        *lock(&self.3) = Some((nth, Meanwhile::Deployed(Box::new(revision))));
    }

    /// Nothing answers any more right after the `nth` such read from now.
    pub fn fail_reads_after(&self, nth: u32) {
        *lock(&self.3) = Some((nth, Meanwhile::Gone));
    }

    fn answered(&self) {
        let mut waits = lock(&self.3);
        let Some((left, meanwhile)) = waits.take() else { return };
        if left > 1 {
            *waits = Some((left - 1, meanwhile));
            return;
        }
        let (project, branch) = match meanwhile {
            Meanwhile::Removed(project, branch) => (project, branch),
            Meanwhile::Deployed(new) => {
                lock(&self.0).revisions.entry(new.project.clone()).or_default().push(*new);
                return;
            }
            Meanwhile::Gone => return self.fail_reads(true),
        };
        let removed = Removed { at: Timestamp::from_millis(0), by: "ana".to_owned() };
        // All there are, so there is no newest one that could be unknown.
        let _ = lock(&self.0).remove(&project, &branch, None, &removed);
    }

    /// What `project`'s production serves, as Postgres reads it for a list: nothing where its alias does not read back.
    async fn listed_alias(&self, project: &ProjectId) -> Result<Option<RevisionId>, DeploymentStoreError> {
        self.reads("aliases", |_| false)?;
        let unread = lock(&self.0).unreadable.1.contains(project);
        Ok(if unread { None } else { self.alias(project).await?.current().cloned() })
    }

    fn written(&self) -> Result<(), DeploymentStoreError> {
        let left = self.1.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(1));
        if left == Ok(1) {
            return Err(DeploymentStoreError::Unavailable("the connection was lost".to_owned()));
        }
        Ok(())
    }
}

impl DeploymentStore for MemoryDeployments {
    async fn add_revision(&self, revision: Revision) -> Result<(), DeploymentStoreError> {
        lock(&self.0).add(revision);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)] // mirrors DeploymentStore::set_status
    async fn set_status(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        status: RevisionStatus,
        failure: Option<String>,
        warnings: Vec<String>,
        commit: Option<String>,
        commit_message: Option<String>,
    ) -> Result<(), DeploymentStoreError> {
        self.written()?;
        let mut data = lock(&self.0);
        let found =
            data.revisions.get_mut(project).and_then(|all| all.iter_mut().find(|r| &r.id == revision));
        let found = found.ok_or_else(|| DeploymentStoreError::UnknownRevision(revision.clone()))?;
        found.status = status;
        found.failure = failure.map(without_nul);
        found.warnings = warnings.into_iter().map(without_nul).collect();
        found.commit = found.commit.take().or(commit);
        found.commit_message = found.commit_message.take().or(commit_message.map(without_nul));
        Ok(())
    }

    async fn set_running(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        running: Running,
    ) -> Result<(), DeploymentStoreError> {
        let mut data = lock(&self.0);
        let found =
            data.revisions.get_mut(project).and_then(|all| all.iter_mut().find(|r| &r.id == revision));
        found.ok_or_else(|| DeploymentStoreError::UnknownRevision(revision.clone()))?.running = Some(running);
        Ok(())
    }

    async fn set_smoke(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        smoke: SmokeTest,
    ) -> Result<(), DeploymentStoreError> {
        let mut data = lock(&self.0);
        let found =
            data.revisions.get_mut(project).and_then(|all| all.iter_mut().find(|r| &r.id == revision));
        found.ok_or_else(|| DeploymentStoreError::UnknownRevision(revision.clone()))?.smoke = Some(smoke);
        Ok(())
    }

    async fn revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<Revision>, DeploymentStoreError> {
        self.reads("revisions", |data| data.unreadable.0.contains(revision))?;
        let found = lock(&self.0)
            .revisions
            .get(project)
            .and_then(|all| all.iter().find(|r| &r.id == revision).cloned());
        self.answered();
        Ok(found)
    }

    async fn revisions(&self, project: &ProjectId) -> Result<Vec<Revision>, DeploymentStoreError> {
        self.2.one_more();
        let all = lock(&self.0)
            .revisions
            .get(project)
            .map(|all| all.iter().rev().cloned().collect())
            .unwrap_or_default();
        self.answered();
        Ok(all)
    }

    async fn building(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let data = lock(&self.0);
        let all = projects.iter().filter_map(|project| data.revisions.get(project)).flatten();
        let building = all.filter(|r| r.status == RevisionStatus::Building && named.contains(&r.id));
        Ok(building.map(|r| r.id.clone()).collect())
    }

    async fn named(&self, named: &BTreeSet<(ProjectId, RevisionId)>) -> Result<Named, DeploymentStoreError> {
        let mut all = Named::new();
        for (project, id) in named {
            let unreadable = lock(&self.0).unreadable.clone();
            if unreadable.0.contains(id) || unreadable.1.contains(project) {
                self.reads("revisions", |_| false)?;
                continue;
            }
            if let Some(revision) = self.revision(project, id).await? {
                all.insert((project.clone(), id.clone()), (revision, self.alias(project).await?));
            }
        }
        Ok(all)
    }

    async fn alias(&self, project: &ProjectId) -> Result<ProductionAlias, DeploymentStoreError> {
        self.reads("aliases", |data| data.unreadable.1.contains(project))?;
        let alias = lock(&self.0).aliases.get(project).cloned().unwrap_or_default();
        self.answered();
        Ok(alias)
    }

    async fn standing(&self, projects: &[ProjectId]) -> Result<Vec<Standing>, DeploymentStoreError> {
        let mut all = Vec::with_capacity(projects.len());
        for project in projects {
            let revisions = self.revisions(project).await?;
            let serves = self.listed_alias(project).await?;
            let production = revisions.iter().find(|r| Some(&r.id) == serves.as_ref()).cloned();
            all.push(Standing { project: project.clone(), newest: revisions.into_iter().next(), production });
        }
        Ok(all)
    }

    async fn routed(&self, projects: &[ProjectId]) -> Result<Vec<Routed>, DeploymentStoreError> {
        let mut all = Vec::with_capacity(projects.len());
        for project in projects {
            let mut branches = BTreeSet::new();
            let ready = self.revisions(project).await?.into_iter();
            let ready = ready.filter(|r| r.answers_for_its_branch() && branches.insert(r.branch.clone()));
            let ready = ready.collect();
            let production = self.listed_alias(project).await?;
            all.push(Routed { project: project.clone(), production, ready });
        }
        Ok(all)
    }

    async fn save_alias(
        &self,
        project: &ProjectId,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> Result<(), DeploymentStoreError> {
        self.written()?;
        let mut data = lock(&self.0);
        let stored = data.aliases.get(project).map_or(0, ProductionAlias::version);
        if stored != read_at {
            return Err(DeploymentStoreError::Conflict);
        }
        data.aliases.insert(project.clone(), alias.clone());
        Ok(())
    }

    async fn removed(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, DeploymentStoreError> {
        let happens = lock(&self.0).happens.take();
        if let Some(happens) = happens {
            happens(self);
        }
        let data = lock(&self.0);
        let all = projects.iter().filter_map(|project| data.revisions.get(project)).flatten();
        Ok(all.filter(|r| r.removed.is_some() && named.contains(&r.id)).map(|r| r.id.clone()).collect())
    }

    async fn remove_branch(
        &self,
        project: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: Removed,
    ) -> Result<Vec<RevisionId>, DeploymentStoreError> {
        lock(&self.0).remove(project, branch, newest, &removed)
    }
}

impl MemoryDeployments {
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
    use super::*;

    weft_testkit::deployment_store_contract!((MemoryDeployments::default(), ()));
    weft_testkit::removed_deployments_contract!((MemoryDeployments::default(), ()));
    weft_testkit::named_deployments_contract!((MemoryDeployments::default(), ()));
    weft_testkit::deployment_history_contract!((MemoryDeployments::default(), ()));
    weft_testkit::keyed_revisions_contract!((MemoryDeployments::default(), ()));
}
