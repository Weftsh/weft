//! Where the control plane keeps the values of DNS-01 challenges its servers asked it to publish (decision 0101),
//! each under a lease: a value its router never takes back, because the router stopped, is taken down once its
//! lease runs out.

use std::future::Future;

use weft_domain::{ServerId, Timestamp};

use crate::ServerStoreError;

/// A server's value at a challenge name, kept until `until`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredChallenge {
    pub server: ServerId,
    pub name: String,
    pub value: String,
    pub until: Timestamp,
}

/// The challenges servers asked for, each kept by (server, name, value).
///
/// - `store_challenge` keeps `challenge` until its `until`: the same server, name and value again moves its lease.
///   It forgets every challenge whose lease ran out by `now`.
/// - `drop_challenge` takes the server's value at `name` away and leaves every other server's, the same value
///   included; one never kept, or forgotten already, is no error.
/// - `live_challenges` lists those whose lease runs past `now`, in order of name, value, then server.
pub trait ChallengeStore: Send + Sync {
    fn store_challenge(
        &self,
        challenge: StoredChallenge,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn drop_challenge(
        &self,
        server: &ServerId,
        name: &str,
        value: &str,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn live_challenges(
        &self,
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<StoredChallenge>, ServerStoreError>> + Send;
}
