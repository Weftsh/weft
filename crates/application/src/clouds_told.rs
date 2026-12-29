//! What becomes of a server Weft made in a cloud, told to its team in the store's step that writes it down
//! (`specs/tla/ServerTold.tla`): both are made or neither, so a store that fails in between, or a control plane that
//! stops, leaves the server as it was, and the next look asks the provider again and tells of it then.

use weft_domain::{Activity, CloudServer};
use weft_ports::{
    ActivityStore, AlertStore, Clock, ComputeProvider, DeploymentStore, DomainStore, EdgeStore, Ids,
    JobQueue, MetricStore, ProjectStore, Sealer, ServerStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
    TellsOfSpreads,
};

use crate::autoscale_moves::Did;
use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::clouds::CloudError;

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A> + TellsOfSpreads<A>,
    Cl: TellsOfClouds<A>,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: DomainStore,
    Me: MetricStore,
    Dp: DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Destroys `server`, retired already, and forgets it with the entry that says so and `why`: the entry, or `None`
    /// where another control plane (or a person) forgot it first, and told of it. For `leaving` to do, as every step
    /// that takes a server away.
    pub(crate) async fn destroy_telling(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        why: &str,
    ) -> Result<Option<Activity>, CloudError> {
        self.cloud().unmake(provider, server).await?;
        let what = format!("destroyed {} in {}", server.id, server.kind.as_str());
        let word = self.moving().word(AUTOSCALER, what, why.to_owned());
        let told = self.clouds.forget_telling(self.activity, self.team, &server.id, &word).await?;
        Ok(told.then_some(word.entry))
    }

    /// Retires `server`, which is drained and runs no apps, and destroys it, because of `why`: what it did, or `None`
    /// when another control plane (or a person) got there first.
    pub(crate) async fn retire_and_destroy(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        why: &str,
    ) -> Result<Option<Did>, AutoscaleError> {
        let id = &server.id;
        let leave = async {
            if !self.servers.retire(id).await? {
                return Ok(None);
            }
            match self.destroy_telling(provider, server, why).await {
                Ok(told) => Ok(told.map(Did::Told)),
                Err(error) if of_the_store(&error) => Err(error.into()),
                // What its provider says against it is said, and mailed, by the upkeep of the next look.
                Err(_) => Ok(Some(Did::ToTell(format!("retired {id}, to remove it"), true))),
            }
        };
        match self.leaving(provider, server, leave).await {
            // The address came to it since the look began: the next one keeps it.
            Err(AutoscaleError::Clouds(CloudError::InEdge { .. })) => Ok(None),
            Err(AutoscaleError::Clouds(error)) if !of_the_store(&error) => {
                Ok(Some(Did::ToTell(format!("kept {id}, which runs no apps: {error}"), false)))
            }
            left => left,
        }
    }
}

/// Whether Weft's own store failed, which says nothing of what the provider did: its words are `CloudError::Provider`.
pub(crate) fn of_the_store(error: &CloudError) -> bool {
    matches!(error, CloudError::Unavailable(_))
}
