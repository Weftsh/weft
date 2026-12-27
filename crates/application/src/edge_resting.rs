//! A look at an edge address that is where its record says (decision 1253, `specs/tla/EdgeAddress.tla`): the provider is
//! asked by what the pass read once for all teams, with no lock and no statement of its own. It writes nothing and asks
//! for no move. Wherever it finds something to do, `Edge::bring_provider` reads again under the team's edge lock, so
//! what a pass read may be old by the time a provider answers.

use weft_domain::{CloudAccount, CloudServer, EdgeRecord, TeamId};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids, ProviderError, Sealer,
    ServerStore,
};

use crate::clouds::CloudError;
use crate::edge::{Brought, Edge, EdgeError};

/// A team's edge as a pass read it, with that team's own account and servers in the edge's cloud.
#[derive(Debug, Clone)]
pub struct EdgeRead {
    edge: EdgeRecord,
    account: Option<CloudAccount>,
    made: Vec<CloudServer>,
}

impl EdgeRead {
    /// What `clouds` keeps for the teams of `edges`, in one read of the accounts and one of the servers; in none where
    /// there is no edge.
    pub async fn all(clouds: &impl CloudStore, edges: Vec<EdgeRecord>) -> Result<Vec<Self>, CloudError> {
        if edges.is_empty() {
            return Ok(Vec::new());
        }
        let teams: Vec<TeamId> = edges.iter().map(|edge| edge.team.clone()).collect();
        let accounts = clouds.accounts_of(&teams).await?;
        let made = clouds.servers_of(&teams).await?;
        let read = edges.into_iter().map(|edge| Self {
            account: accounts.iter().find(|a| a.team == edge.team && a.kind == edge.cloud).cloned(),
            made: made.iter().filter(|m| m.team == edge.team && m.kind == edge.cloud).cloned().collect(),
            edge,
        });
        Ok(read.collect())
    }

    pub const fn team(&self) -> &TeamId {
        &self.edge.team
    }
}

impl<S, Cl, A, X, I, C> Edge<'_, S, Cl, A, X, I, C>
where
    S: ServerStore + EdgeStore,
    Cl: CloudStore,
    A: ActivityStore + AlertStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// `bring_provider`, but for an address that rests where `read` says, or whose provider cannot be reached: that is
    /// all there is to a look at those.
    pub async fn bring_unless_at_rest(&self, provider: &impl ComputeProvider, read: &EdgeRead) -> Brought {
        match self.glance(provider, read).await {
            Some(brought) => brought,
            None => self.bring_provider(provider).await,
        }
    }

    /// Asks the provider where the address is, with no lock (the model's `Glance` and `Glanced`). `None` where there is
    /// more to do, or nothing to ask by: only an edge whose record says that the address rests at its holder is asked
    /// about, as one that names another server too is to forget it (`EdgeAddressToldMC.must-fail-glanced`).
    async fn glance(&self, provider: &impl ComputeProvider, read: &EdgeRead) -> Option<Brought> {
        let edge = &read.edge;
        if !edge.on() || edge.region.is_none() {
            return None;
        }
        let holder = edge.rests_at()?;
        let machine = read.made.iter().find(|made| &made.id == holder)?.machine.as_ref()?;
        let token = self.cloud().token(read.account.as_ref()?).ok()?;
        match provider.address(&token, &edge.address_id).await {
            Ok(now) if now.routed_to.as_deref() == Some(machine.as_str()) => Some(Brought::nothing()),
            Err(error @ ProviderError::Unavailable(_)) => {
                let error = EdgeError::Provider { kind: edge.cloud.as_str(), error };
                Some(Brought { told: Err(error), ..Brought::nothing() })
            }
            Ok(_) | Err(_) => None,
        }
    }
}
