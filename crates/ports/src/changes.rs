//! Word that something of a team changed, between the control planes that share a store (decision 0043): how a
//! claim held on one control plane hears of a deploy made on another.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_domain::TeamId;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangeFeedError {
    #[error("the change feed is unavailable: {0}")]
    Unavailable(String),
}

/// What a listener hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Something of this team changed.
    Team(TeamId),
    /// Something may have changed for anyone: the change was no one team's, or the listener was away and does
    /// not know what it missed.
    Everyone,
}

/// A listener at work: it hears for as long as it is polled, and never ends. Whoever asked for it runs it where its end,
/// by a panic say, is seen: an adapter that ran it on a task of its own would leave a control plane that hears nothing
/// and goes on as if nothing changed.
pub type Listening = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Announcements, heard by every control plane on the store.
///
/// - `announce` tells every listener on the store, on this control plane and every other, that something of
///   `team` changed (`None`: of anyone). Made after the change is in the store, never before
///   (`specs/tla/HeldClaim.tla`).
/// - `listen` hears every announcement made from when it answers, for as long as what it answers with is polled. A
///   listener that loses its way to the store and finds it again hears `Heard::Everyone`, for what it may have missed.
pub trait ChangeFeed: Send + Sync {
    fn announce(&self, team: Option<&TeamId>) -> impl Future<Output = Result<(), ChangeFeedError>> + Send;

    fn listen(
        &self,
        heard: Arc<dyn Fn(Heard) + Send + Sync>,
    ) -> impl Future<Output = Result<Listening, ChangeFeedError>> + Send;
}
