//! Where the team's apps are, as the autoscaler counts them (decision 0071): where each is placed, the moves in
//! flight, the productions a custom domain pins to their server, the servers still forwarding a pinned
//! production's domains after it moved off them, productions' spreads, and the apps no other server can get the build
//! of.

use std::collections::BTreeSet;

use weft_domain::{EnvTarget, Move, Placement, ProjectId, Spread};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::lingering::Lingering;
use crate::moving::{MoveError, Moving};
use crate::pinned::Pinned;

#[derive(Debug, Clone, Default)]
pub struct Whereabouts {
    pub placements: Vec<Placement>,
    /// Moves in flight.
    pub moving: Vec<Move>,
    /// Each production a custom domain on an address pins, with those domains (`crate::pinned`).
    pub pinned: Pinned,
    /// Productions that moved off a server that still forwards their domains (`crate::lingering`).
    pub lingering: Vec<Lingering>,
    /// Productions' spreads across servers (decision 0178).
    pub spreads: Vec<Spread>,
    /// The team's apps with their only build on the server they run on (`crate::only_builds`): empty until the
    /// autoscaler asks, which moves and spreads none of them.
    pub only_builds: BTreeSet<(ProjectId, EnvTarget)>,
}

impl Whereabouts {
    /// Whether `project`'s `environment` has its only build on the server it runs on.
    pub(crate) fn only_here(&self, project: &ProjectId, environment: EnvTarget) -> bool {
        self.only_builds.contains(&(project.clone(), environment))
    }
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
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
        let moving = self.servers.moving().await?;
        let pinned = self.pinned().await?;
        let lingering = self.lingering_among(&pinned, &placements).await?;
        Ok(Whereabouts { placements, moving, pinned, lingering, spreads, only_builds: BTreeSet::new() })
    }
}
