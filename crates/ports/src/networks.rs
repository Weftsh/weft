//! Where a team's private networks are kept (decision 0167): each one's name, the projects it holds, and whether its
//! previews may reach production.

use std::future::Future;

use weft_domain::TeamId;
use weft_domain::network::{Network, NetworkChange, NetworkError, NetworkName};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetworkStoreError {
    #[error("the team already has a network named {0}")]
    NameTaken(NetworkName),
    #[error("a team has at most {} networks", weft_domain::network::MAX_NETWORKS)]
    TooMany,
    #[error(transparent)]
    Refused(#[from] NetworkError),
    #[error("networks are unavailable: {0}")]
    Unavailable(String),
}

/// A team's networks.
///
/// - `of_team` lists a team's networks by name, each with its projects; `find` one of them.
/// - `create` refuses a name the team already has, and a network past the team's `MAX_NETWORKS`, judged under one lock
///   so two at once never pass the limit together.
/// - `change` applies one `NetworkChange` to the network as it is when the store holds it, never to a copy read
///   earlier, so two changes at once both land; a change the network refuses (`TooManyProjects`) leaves it as it was.
///   It answers the network as changed, or `None` when the team has none by that name.
/// - `delete` says whether the team had that network. Another team's network of the same name is never touched.
pub trait NetworkStore: Send + Sync {
    fn of_team(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Network>, NetworkStoreError>> + Send;

    fn find(
        &self,
        team: &TeamId,
        name: &NetworkName,
    ) -> impl Future<Output = Result<Option<Network>, NetworkStoreError>> + Send;

    fn create(&self, network: Network) -> impl Future<Output = Result<(), NetworkStoreError>> + Send;

    fn change(
        &self,
        team: &TeamId,
        name: &NetworkName,
        change: NetworkChange,
    ) -> impl Future<Output = Result<Option<Network>, NetworkStoreError>> + Send;

    fn delete(
        &self,
        team: &TeamId,
        name: &NetworkName,
    ) -> impl Future<Output = Result<bool, NetworkStoreError>> + Send;
}
