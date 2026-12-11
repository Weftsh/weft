//! Where the team's apps are, as the autoscaler counts them (decision 0071): where each is placed, the moves in
//! flight, the productions a custom domain pins to their server, the servers still forwarding a pinned
//! production's domains after it moved off them, and productions' spreads.

use std::collections::BTreeMap;

use weft_domain::{CustomDomain, Move, Placement, ProjectId, Spread};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::lingering::Lingering;
use crate::moving::{MoveError, Moving};
use crate::pinned::pinned_productions;

#[derive(Debug, Clone, Default)]
pub struct Whereabouts {
    pub placements: Vec<Placement>,
    /// Moves in flight.
    pub moving: Vec<Move>,
    /// Each production a custom domain on an address pins, with those domains (`crate::pinned`).
    pub pinned: BTreeMap<ProjectId, Vec<CustomDomain>>,
    /// Productions that moved off a server that still forwards their domains (`crate::lingering`).
    pub lingering: Vec<Lingering>,
    /// Productions' spreads across servers (decision 0178).
    pub spreads: Vec<Spread>,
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
    /// Where the team's apps are, read once.
    pub async fn whereabouts(&self) -> Result<Whereabouts, MoveError> {
        let placements = self.servers.placements().await?;
        let moving = self.servers.moving().await?;
        let pinned = pinned_productions(self.domains, self.published).await?;
        let lingering = self.lingering_among(&pinned, &placements).await?;
        let spreads = self.servers.spreads().await?;
        Ok(Whereabouts { placements, moving, pinned, lingering, spreads })
    }
}
