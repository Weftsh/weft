//! What a server forwards once a move off it is over (decision 0071): a production's custom domains that reached it
//! by that server's address, which only the domain's owner can point at the server it runs on now. Until the server
//! is removed, it sends what reaches it for them on to wherever production runs, and the server there believes who
//! asked from it.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{CustomDomain, EnvTarget, MoveId, MovePhase, Placement, ProjectId, ServerId, Standing};
use weft_ports::{
    ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, ServerStoreError,
    SpreadStore,
};

use crate::moving::{MoveError, Moving};
use crate::pinned::pinned_productions;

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
    pub async fn lingering(&self) -> Result<Vec<Lingering>, MoveError> {
        let pinned = pinned_productions(self.domains, self.published).await?;
        if pinned.is_empty() {
            return Ok(Vec::new());
        }
        let placements = self.servers.placements().await?;
        Ok(self.lingering_among(&pinned, &placements).await?)
    }

    /// `lingering`, given the productions custom domains pin and where every app is placed.
    pub(crate) async fn lingering_among(
        &self,
        pinned: &BTreeMap<ProjectId, Vec<CustomDomain>>,
        placements: &[Placement],
    ) -> Result<Vec<Lingering>, ServerStoreError> {
        if pinned.is_empty() {
            return Ok(Vec::new());
        }
        let runs_on = |project: &ProjectId| {
            placements
                .iter()
                .find(|p| &p.project == project && p.environment == EnvTarget::Production)
                .map(|p| p.server.clone())
        };
        let mut found = Vec::new();
        let records = self.servers.list(self.team).await?;
        for record in records.iter().filter(|r| r.standing != Standing::Retired) {
            let mut seen = BTreeSet::new();
            for moved in self.servers.moves_off(&record.id).await? {
                if &moved.team != self.team || moved.environment != EnvTarget::Production {
                    continue;
                }
                if !seen.insert(moved.project.clone()) {
                    continue;
                }
                let (Some(domains), MovePhase::Done | MovePhase::Cancelled) =
                    (pinned.get(&moved.project), moved.phase)
                else {
                    continue;
                };
                let Some(to) = runs_on(&moved.project).filter(|to| to != &record.id) else { continue };
                found.push(Lingering {
                    from: record.id.clone(),
                    to,
                    project: moved.project,
                    id: moved.id,
                    domains: domains.clone(),
                });
            }
        }
        Ok(found)
    }
}
