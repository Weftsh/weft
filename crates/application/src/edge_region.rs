//! The region a team's edge address was made in (decision 0086), which says which servers the provider routes it to.

use weft_domain::EdgeRecord;
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore, Ids, Sealer, ServerStore,
};

use crate::cloud_errors::CloudError;
use crate::edge::{Edge, EdgeError};

impl<S, Cl, A, X, I, C> Edge<'_, S, Cl, A, X, I, C>
where
    S: ServerStore + EdgeStore,
    Cl: CloudStore,
    A: ActivityStore + AlertStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Keeps the region `edge`'s address was made in. One made before Weft kept it is where the server is that the provider
    /// routes it to, which is kept from then on: once that server is gone, nothing says it any more. Nothing is kept
    /// while neither says.
    pub(crate) async fn made_in(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        edge: &EdgeRecord,
    ) -> Result<(), EdgeError> {
        if edge.region.is_some() {
            return Ok(());
        }
        let routed_to = provider.address(token, &edge.address_id).await.ok().and_then(|now| now.routed_to);
        let Some(machine) = routed_to else { return Ok(()) };
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        let mut there = made.into_iter().filter(|server| server.kind == edge.cloud);
        let there = there.find(|server| server.machine.as_ref().is_some_and(|id| id.as_str() == machine));
        let Some(server) = there else { return Ok(()) };
        let written = self.servers.edge_made_in(edge, &server.region).await?;
        if !written {
            // Already set, or the edge moved on: the next look reads again.
        }
        Ok(())
    }
}
