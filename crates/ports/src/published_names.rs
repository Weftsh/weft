//! Where the control plane keeps at which addresses it has published each of Weft's own names (decision 0210,
//! `specs/tla/CertificateOrders.tla`): what a names pass found or wrote at the provider, and what every server's routing
//! table says of the name.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;
use std::collections::BTreeSet;
use std::future::Future;

use weft_domain::TeamId;

use crate::ServerStoreError;

/// One of `team`'s names on Weft's domains, and the addresses it is published at: one at least.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedName {
    pub name: String,
    pub team: TeamId,
    pub addresses: BTreeSet<IpAddr>,
}

/// The names Weft has published, each kept by (team, name).
///
/// - `published_names` lists every team's, in order of name, then team; and `published_names_of` one team's.
/// - `record_published` forgets each of `gone`, a team and its name, and keeps each of `kept` (every one in it once) in
///   place of what was kept of that team's name; all of it or nothing. One in `gone` that was never kept is no error, and
///   no team's name touches another's. Control planes that record at once do so one after the other.
pub trait PublishedNameStore: Send + Sync {
    fn published_names(&self) -> impl Future<Output = Result<Vec<PublishedName>, ServerStoreError>> + Send;

    fn published_names_of(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<PublishedName>, ServerStoreError>> + Send;

    fn record_published(
        &self,
        kept: &[PublishedName],
        gone: &[(TeamId, String)],
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;
}
