//! Where revisions and each project's production alias are kept.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use weft_domain::{
    PassedByStop, ProductionAlias, ProjectId, Removed, Revision, RevisionId, RevisionStatus, Running,
    SmokeTest,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeploymentStoreError {
    #[error("no revision {0}")]
    UnknownRevision(RevisionId),
    #[error("the production alias changed since it was read")]
    Conflict,
    #[error("deployments are unavailable right now: {0}")]
    Unavailable(String),
}

/// Where a project stands: its newest revision, and the one its production serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub project: ProjectId,
    pub newest: Option<Revision>,
    pub production: Option<Revision>,
}

/// What a server's routing table needs of a project (decision 0162): the revision its production serves, and the
/// newest ready revision of each of its branches that was not removed, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routed {
    pub project: ProjectId,
    pub production: Option<RevisionId>,
    pub ready: Vec<Revision>,
}

/// Deployments, each by the project and the id it was named with, beside its project's alias as it stood then.
pub type Named = BTreeMap<(ProjectId, RevisionId), (Revision, ProductionAlias)>;

/// Revisions and production aliases.
///
/// - `revisions` lists a project's revisions newest first.
/// - `standing` answers for many projects at once, in the order asked, what `revisions` and `alias` would.
/// - `routed` answers for many projects at once, in the order asked: the revision `alias` says production serves,
///   and of `revisions` the newest of each branch that its name may reach (`Revision::answers_for_its_branch`), in
///   their order.
/// - `alias` of a project with none yet is an empty alias at version 0.
/// - `save_alias` is a compare-and-set: it stores `alias` only if the stored alias is still at `read_at`,
///   and otherwise answers `Conflict` and changes nothing (`specs/tla/AliasSwap.tla`).
/// - `make_ready` and `put_live` write only what `Project::lets_go_live` allows, which is compared in the write itself:
///   the write waits for a stop that is under way, and a stop for the write (`Ends` in `specs/tla/ProjectStop.tla`,
///   `ProjectStopMC.must-fail-unchecked.cfg`). A refused one changes nothing and says why. A project that is gone has
///   no deployments: `UnknownRevision`.
pub trait DeploymentStore: Send + Sync {
    fn add_revision(
        &self,
        revision: Revision,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    /// Records how a build ended: why it failed when it did, what its configuration asked for that Weft did not
    /// do, the commit it was built from, and that commit's message when said (decision 0199). A revision's commit
    /// and message, once known, never change: each is kept only when the revision has none.
    #[allow(clippy::too_many_arguments)] // status, failure, warnings, commit and message stay named for each adapter
    fn set_status(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        status: RevisionStatus,
        failure: Option<String>,
        warnings: Vec<String>,
        commit: Option<String>,
        commit_message: Option<String>,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    /// Records that `built`'s build ended ready, with its warnings, commit and commit message as `set_status` keeps them,
    /// if a stop of its project lets it go live. A preview is at its branch's address from then on.
    fn make_ready(
        &self,
        built: &Revision,
    ) -> impl Future<Output = Result<Result<(), PassedByStop>, DeploymentStoreError>> + Send;

    /// Records what a revision's build found it runs (decision 0080), in place of what was recorded before.
    fn set_running(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        running: Running,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    /// Records how a revision's preview answered its smoke test (decision 0084), in place of what was recorded before.
    fn set_smoke(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        smoke: SmokeTest,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    fn revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> impl Future<Output = Result<Option<Revision>, DeploymentStoreError>> + Send;

    fn revisions(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<Revision>, DeploymentStoreError>> + Send;

    /// Which of the revisions `named`, each with its project, are that project's, for what a server says of many at
    /// once: this reads every revision of each project; a store that can answer in one read does so instead.
    fn known(
        &self,
        named: &BTreeSet<(ProjectId, RevisionId)>,
    ) -> impl Future<Output = Result<BTreeSet<(ProjectId, RevisionId)>, DeploymentStoreError>> + Send {
        async move {
            let mut known = BTreeSet::new();
            let projects: BTreeSet<&ProjectId> = named.iter().map(|(project, _)| project).collect();
            for project in projects {
                let its = self.revisions(project).await?.into_iter().map(|r| (project.clone(), r.id));
                known.extend(its.filter(|pair| named.contains(pair)));
            }
            Ok(known)
        }
    }

    /// Which of the revisions `named`, each of one of `projects`, are still building.
    fn building(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> impl Future<Output = Result<BTreeSet<RevisionId>, DeploymentStoreError>> + Send;

    /// Which of the revisions `named`, each of one of `projects`, were removed (`remove_branch`).
    fn removed(
        &self,
        projects: &[ProjectId],
        named: &BTreeSet<RevisionId>,
    ) -> impl Future<Output = Result<BTreeSet<RevisionId>, DeploymentStoreError>> + Send;

    /// Which of the revisions `named`, each with its project, are gone (`Revision::gone`; `Gone` in
    /// `specs/tla/PreviewRemoval.tla`): what a server may delete. One that is not of the project it is named with is
    /// not. This reads what was removed, and after it what each project's production keeps: the other way around, one
    /// promoted and then removed in between would be taken for gone. A store that can answer in one read does so instead.
    fn gone(
        &self,
        named: &BTreeSet<(ProjectId, RevisionId)>,
    ) -> impl Future<Output = Result<BTreeSet<(ProjectId, RevisionId)>, DeploymentStoreError>> + Send {
        async move {
            let mut gone = BTreeSet::new();
            let projects: BTreeSet<&ProjectId> = named.iter().map(|(project, _)| project).collect();
            for project in projects {
                let its = named.iter().filter(|(of, _)| of == project).map(|(_, id)| id.clone()).collect();
                let removed = self.removed(std::slice::from_ref(project), &its).await?;
                let alias = self.alias(project).await?;
                let left = removed.into_iter().filter(|id| !alias.retains(id));
                gone.extend(left.map(|id| (project.clone(), id)));
            }
            Ok(gone)
        }
    }

    /// Those of the revisions `named`, each with its project, that are that project's, for what a server says of many at
    /// once. This reads each one and then its project's alias, the way around `gone` says why; a store that can answer
    /// in one read does so instead, and leaves out, and logs, one it cannot read.
    fn named(
        &self,
        named: &BTreeSet<(ProjectId, RevisionId)>,
    ) -> impl Future<Output = Result<Named, DeploymentStoreError>> + Send {
        async move {
            let mut all = Named::new();
            for (project, id) in named {
                if let Some(revision) = self.revision(project, id).await? {
                    let alias = self.alias(project).await?;
                    all.insert((project.clone(), id.clone()), (revision, alias));
                }
            }
            Ok(all)
        }
    }

    fn alias(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<ProductionAlias, DeploymentStoreError>> + Send;

    /// A project's alias with its deployments, newest first, as `alias` and `revisions` give them. This reads the alias
    /// first and then the deployments, never the other way around: a removal in between has moved the alias on already,
    /// so a write that rests on both would go through (`must-fail-read-first` of `specs/tla/PreviewRemoval.tla`). A store
    /// that can answer in one read does so instead. An alias that cannot be read fails it: never nothing in production.
    fn history(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<(ProductionAlias, Vec<Revision>), DeploymentStoreError>> + Send {
        async move {
            let alias = self.alias(project).await?;
            Ok((alias, self.revisions(project).await?))
        }
    }

    fn save_alias(
        &self,
        project: &ProjectId,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    /// `save_alias` for a build that finished and goes live by itself, if a stop of its project lets it. What a person
    /// points production at is written by `save_alias`, which compares no stop.
    fn put_live(
        &self,
        built: &Revision,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> impl Future<Output = Result<Result<(), PassedByStop>, DeploymentStoreError>> + Send;

    /// Keeps the warnings of `built`, which `put_live` refused, and with them `alias`, which passes over it, as
    /// `save_alias` does: both or neither, so that nothing asks again whether it goes live.
    fn pass_over(
        &self,
        built: &Revision,
        alias: &ProductionAlias,
        read_at: u64,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    /// Marks `branch`'s deployments as `removed` in one step (decision 0258; `Remove` in
    /// `specs/tla/PreviewRemoval.tla`), and says which it marked, newest first: every one up to and with `newest`, or all
    /// there are, whatever its status or environment, but production's builds of a promoted preview (`promoted_from`).
    /// The step moves the version of `project`'s alias on, also of one never saved, so a promote that read it before is
    /// refused its write. One marked before keeps its first time and name, and where nothing is left to mark, nothing
    /// changes. A `newest` that is not a deployment of `project` and `branch` is an `UnknownRevision`.
    fn remove_branch(
        &self,
        project: &ProjectId,
        branch: &str,
        newest: Option<&RevisionId>,
        removed: Removed,
    ) -> impl Future<Output = Result<Vec<RevisionId>, DeploymentStoreError>> + Send;

    /// Where each of `projects` stands, for a list of them (`projects.list`). This reads each one's revisions
    /// and alias in turn; a store that can answer in one read does so instead.
    fn standing(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<Standing>, DeploymentStoreError>> + Send {
        async move {
            let mut all = Vec::with_capacity(projects.len());
            for project in projects {
                let revisions = self.revisions(project).await?;
                let current = self.alias(project).await?.current().cloned();
                let production = current.and_then(|id| revisions.iter().find(|r| r.id == id).cloned());
                all.push(Standing {
                    project: project.clone(),
                    newest: revisions.first().cloned(),
                    production,
                });
            }
            Ok(all)
        }
    }

    /// Those of `projects` with something in production, for a pass over every team's: one whose deployment there cannot
    /// be read is not among them. A store reads no other deployment for it: what a project deployed before only grows,
    /// and `standing` looks through all of it. This reads each one's alias and what it serves in turn; a store that can
    /// answer in one read does so instead.
    fn in_production(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<BTreeSet<ProjectId>, DeploymentStoreError>> + Send {
        async move {
            let mut live = BTreeSet::new();
            for project in projects {
                let Some(serves) = self.alias(project).await?.current().cloned() else { continue };
                if self.revision(project, &serves).await?.is_some() {
                    live.insert(project.clone());
                }
            }
            Ok(live)
        }
    }

    /// Those of `projects` whose alias names a deployment, whether or not that deployment is there or can be read: it
    /// may still be served, which `in_production` does not say. A store reads no deployment for it. This reads each one's
    /// alias in turn; a store that can answer in one read does so instead.
    fn promoted(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<BTreeSet<ProjectId>, DeploymentStoreError>> + Send {
        async move {
            let mut promoted = BTreeSet::new();
            for project in projects {
                if self.alias(project).await?.current().is_some() {
                    promoted.insert(project.clone());
                }
            }
            Ok(promoted)
        }
    }

    /// What each of `projects` routes, for the routing tables servers ask for every few seconds. This reads each
    /// one's revisions and alias in turn; a store that can answer in one read does so instead. It goes through all they
    /// ever deployed, so never for a pass over every team's projects: `in_production` and
    /// `promoted` say which of those are live.
    fn routed(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<Routed>, DeploymentStoreError>> + Send {
        async move {
            let mut all = Vec::with_capacity(projects.len());
            for project in projects {
                let mut branches = BTreeSet::new();
                let ready = self.revisions(project).await?.into_iter();
                let ready = ready.filter(|r| r.answers_for_its_branch() && branches.insert(r.branch.clone()));
                let ready = ready.collect();
                let production = self.alias(project).await?.current().cloned();
                all.push(Routed { project: project.clone(), production, ready });
            }
            Ok(all)
        }
    }
}
