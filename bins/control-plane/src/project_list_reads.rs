//! Reading all that `projects.list` shows of a team (decision 0265): in Postgres in one statement, in memory store by store.

use std::collections::{BTreeMap, BTreeSet};

use weft_adapter_postgres::ProjectList;
use weft_domain::{CustomDomain, Job, ProjectId, RevisionId, TeamId, Timestamp};
use weft_ports::{
    AbuseStore, DeploymentStore, DomainStore, EdgeStore, JobQueue, MoveStore, ProjectStore, ServerStore,
    SpreadStore, StorageStore,
};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadProjectList: Sized {
    /// What `team`'s list of projects is made of, its jobs' leases judged at `now`.
    fn project_list(
        state: &AppState<Self>,
        team: &TeamId,
        now: Timestamp,
    ) -> impl Future<Output = Result<ProjectList, String>> + Send
    where
        Self: crate::stores::Stores;

    /// The custom domains of `project`, of those `read`.
    fn domains_of(
        state: &AppState<Self>,
        read: &ProjectList,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<CustomDomain>, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadProjectList for Postgres {
    async fn project_list(
        state: &AppState<Self>,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<ProjectList, String> {
        state.projects.project_list(team, now).await.map_err(said)
    }

    async fn domains_of(
        _: &AppState<Self>,
        read: &ProjectList,
        project: &ProjectId,
    ) -> Result<Vec<CustomDomain>, String> {
        let own = read.domains.iter().filter(|(_, of)| of == project);
        Ok(own.map(|(domain, _)| domain.clone()).collect())
    }
}

impl ReadProjectList for InMemory {
    async fn project_list(
        state: &AppState<Self>,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<ProjectList, String> {
        let projects = state.projects.list(team).await.map_err(said)?;
        let ids: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).collect();
        let moving = state.servers.moving_in(team).await.map_err(said)?;
        let booked: BTreeSet<ProjectId> =
            moving.iter().filter(|m| m.phase.holds_room()).map(|m| m.project.clone()).collect();
        let booked: Vec<ProjectId> = booked.into_iter().collect();
        // Before where each stands: production that moves between the two is then said to have moved, or to be about to.
        let mut aliases = BTreeMap::new();
        for id in &ids {
            aliases.insert(id.clone(), state.deployments.alias(id).await.map_err(said)?);
        }
        let routed = state.deployments.routed(&booked).await.map_err(said)?;
        // Those that wait first: one handed out between the two is then among both.
        let waiting = state.jobs.waiting(&ids, now).await.map_err(said)?;
        let leased = state.jobs.leased(&ids, now).await.map_err(said)?;
        let builds = waiting.iter().chain(&leased).filter(|job| !job.kind.is_run());
        let revisions: BTreeSet<RevisionId> = builds.map(|job: &Job| job.kind.revision().clone()).collect();
        let named: Vec<RevisionId> = revisions.iter().cloned().collect();
        // Where domains are not checked no address rests on them, and the list is shown though they cannot be read.
        let domains = match &state.domain_checks {
            Some(_) => state.custom_domains.of_projects(&ids).await.map_err(said)?,
            None => Vec::new(),
        };
        Ok(ProjectList {
            aliases,
            stands: state.deployments.standing(&ids).await.map_err(said)?,
            takedowns: state.reports.taken_down_of(&ids).await.map_err(said)?,
            domains,
            edge: state.servers.edge(team).await.map_err(said)?,
            servers: state.servers.list(team).await.map_err(said)?,
            // Before the placements: a spread that becomes the home between the two is read as both, never as neither.
            spreads: state.servers.spreads_of(&ids).await.map_err(said)?,
            placements: state.servers.placements_of(&ids).await.map_err(said)?,
            moving,
            routed: routed.into_iter().flat_map(|of| of.ready).collect(),
            prebuilds: state.jobs.prebuilds(&ids, &named, now).await.map_err(said)?,
            building: state.deployments.building(&ids, &revisions).await.map_err(said)?,
            waiting,
            leased,
            bucket: state.storage.connection(team).await.map_err(said)?.is_some(),
            projects,
        })
    }

    /// Asked for by themselves: where they are not checked, `project_list` leaves them out.
    async fn domains_of(
        state: &AppState<Self>,
        _: &ProjectList,
        project: &ProjectId,
    ) -> Result<Vec<CustomDomain>, String> {
        state.custom_domains.list(project).await.map_err(said)
    }
}
