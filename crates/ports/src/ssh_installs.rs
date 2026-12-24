//! The installs over SSH that run on each server, and when Weft gives its own key to one up (decision 0251;
//! `specs/tla/SshKeyGivenUp.tla`).

use std::future::Future;

use weft_domain::{ServerConnection, ServerId, Timestamp};

use crate::ServerStoreError;

/// An install over SSH that is about to sign in.
#[derive(Debug, Clone, Copy)]
pub struct InstallBegun<'a> {
    pub server: &'a ServerId,
    /// The stamp in the script it runs (decision 0180).
    pub stamp: u64,
    /// The public half of the key it read, and signs in with.
    pub public_key: &'a str,
    /// Whether its team asks that the key be kept. Not asked, the choice made before stands.
    pub keep_key: bool,
    pub at: Timestamp,
}

/// The installs over SSH of each connected server, and the servers whose key is due to go by them
/// (`weft_domain::ServerConnection::key_due`).
///
/// - `begin_install` writes an install down as running, and the choice to keep the key if it asks for that, only if the
///   connection still holds the key the install read, and says whether it did: one step that `give_up_key` cannot come
///   between. A stamp the server has an install for already is an error. It may forget the server's installs that have
///   ended and are older, so there are never many.
/// - `end_install` writes down how the server's install stamped `stamp` ended: late too, once it counted as failed. One
///   that is not there, or has said how it ended, changes nothing.
/// - `keys_due` lists the servers, every team's, whose key is due at `now`, by id.
/// - `give_up_key` forgets the server's key if it is due at `now` and returns the connection as it was, the key with it;
///   otherwise it changes nothing. Looking and forgetting are one step: of two at once, one gets the key, and none does
///   once an install has begun.
///
/// A connection that is forgotten (`ServerStore::disconnect`) takes its installs with it.
pub trait SshInstallStore: Send + Sync {
    fn begin_install(
        &self,
        install: InstallBegun<'_>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn end_install(
        &self,
        server: &ServerId,
        stamp: u64,
        worked: bool,
    ) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn keys_due(
        &self,
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<ServerId>, ServerStoreError>> + Send;

    fn give_up_key(
        &self,
        server: &ServerId,
        now: Timestamp,
    ) -> impl Future<Output = Result<Option<ServerConnection>, ServerStoreError>> + Send;
}
