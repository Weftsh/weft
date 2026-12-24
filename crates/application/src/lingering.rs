//! What a server forwards once a move off it is over (decision 0071): a production's custom domains that reached it
//! by that server's address, which only the domain's owner can point at the server it runs on now. Until the server
//! is removed, it sends what reaches it for them on to wherever production runs, and the server there believes who
//! asked from it.

use weft_domain::{
    CustomDomain, EnvTarget, Move, MoveId, MovePhase, Placement, Project, ProjectId, ServerId, ServerRecord,
    Standing,
};
use weft_ports::{
    ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, ServerStoreError,
    SpreadStore,
};

use crate::moving::{MoveError, Moving};
use crate::pinned::{Pinned, pinned_productions};

/// One production's domains that a server it moved off still forwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lingering {
    /// The server production moved off, which forwards.
    pub from: ServerId,
    /// The server production runs on now, which takes what it forwards.
    pub to: ServerId,
    pub project: ProjectId,
    /// The move off `from` that this outlasts.
    pub id: MoveId,
    /// The domains that reach production by an address.
    pub domains: Vec<CustomDomain>,
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Every production of the team that moved off a server it has not removed, onto another, with custom domains
    /// that reach it by an address: those the server it left forwards. Only the newest move of each production off
    /// each server counts, and only once it is over: one in flight forwards through its own window. One cancelled
    /// before its switch left production where it was, which no server forwards to itself; one ended after it, by a
    /// failure of the server it moved to (decision 0177), leaves its domains on the server it left, as one done does.
    ///
    /// Given what was read of the team before: its projects, its servers, and where its apps are placed.
    pub async fn lingering(
        &self,
        projects: &[Project],
        servers: &[ServerRecord],
        placements: &[Placement],
    ) -> Result<Vec<Lingering>, MoveError> {
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let pinned = pinned_productions(self.domains, &ids, self.published).await?;
        Ok(self.lingering_off(&pinned, placements, servers).await?)
    }

    /// The team's productions custom domains pin.
    pub(crate) async fn pinned(&self) -> Result<Pinned, MoveError> {
        let projects = self.projects.list(self.team).await?;
        let ids: Vec<ProjectId> = projects.into_iter().map(|project| project.id).collect();
        Ok(pinned_productions(self.domains, &ids, self.published).await?)
    }

    /// `lingering`, given the team's productions custom domains pin and where its apps are placed.
    pub async fn lingering_among(
        &self,
        pinned: &Pinned,
        placements: &[Placement],
    ) -> Result<Vec<Lingering>, ServerStoreError> {
        // Asked for every routing table: most teams pin nothing, and need no servers read to say so.
        if pinned.is_empty() {
            return Ok(Vec::new());
        }
        self.lingering_off(pinned, placements, &self.servers.list(self.team).await?).await
    }

    /// `lingering_among`, given the team's servers too.
    async fn lingering_off(
        &self,
        pinned: &Pinned,
        placements: &[Placement],
        servers: &[ServerRecord],
    ) -> Result<Vec<Lingering>, ServerStoreError> {
        if pinned.is_empty() {
            return Ok(Vec::new());
        }
        let kept: Vec<ServerId> = kept(servers).cloned().collect();
        let ids: Vec<ProjectId> = pinned.keys().cloned().collect();
        let last_off = self.servers.last_off(&kept, &ids).await?;
        Ok(lingering_by(last_off, pinned, placements, servers))
    }
}

/// The servers not removed: only those forward.
fn kept(servers: &[ServerRecord]) -> impl Iterator<Item = &ServerId> {
    servers.iter().filter(|record| record.standing != Standing::Retired).map(|record| &record.id)
}

/// `Moving::lingering`, given all it rests on: the newest move of each production off each server (`last_off`), the
/// productions custom domains pin, where the team's apps are placed, and its servers.
pub fn lingering_by(
    last_off: Vec<Move>,
    pinned: &Pinned,
    placements: &[Placement],
    servers: &[ServerRecord],
) -> Vec<Lingering> {
    let runs_on = |project: &ProjectId| {
        placements
            .iter()
            .find(|p| &p.project == project && p.environment == EnvTarget::Production)
            .map(|p| p.server.clone())
    };
    let mut found = Vec::new();
    for moved in last_off {
        let (Some(domains), MovePhase::Done | MovePhase::Cancelled) =
            (pinned.get(&moved.project), moved.phase)
        else {
            continue;
        };
        if !kept(servers).any(|server| *server == moved.from) {
            continue;
        }
        let Some(to) = runs_on(&moved.project).filter(|to| to != &moved.from) else { continue };
        found.push(Lingering {
            from: moved.from,
            to,
            project: moved.project,
            id: moved.id,
            domains: domains.clone(),
        });
    }
    found
}
