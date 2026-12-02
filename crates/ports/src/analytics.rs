//! Where product analytics go (decision 0028).

use std::future::Future;

use weft_domain::Captured;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnalyticsError {
    #[error("analytics are unavailable: {0}")]
    Unavailable(String),
}

/// Takes events. Callers never let a failure here change what a person's request does: analytics are sent
/// on the side and a failure is only logged.
///
/// - `capture` sends a batch, in order; an empty batch sends nothing.
pub trait Analytics: Send + Sync {
    fn capture(&self, events: Vec<Captured>) -> impl Future<Output = Result<(), AnalyticsError>> + Send;
}
