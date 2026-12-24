//! Where the control plane's own log lines go when its operator has them sent on (decision 0252). What customers' apps
//! print is another port, [`crate::logs`], and never comes through here.

use std::future::Future;

use weft_domain::log_line::LeavingLine;

/// Why a batch was not taken. It never holds the key the lines are sent with, nor a line: whoever logs it would send it
/// on with the next batch.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlPlaneLogError {
    #[error("the control plane's log lines were not taken: {0}")]
    NotTaken(String),
}

/// Takes lines of the control plane's own log, already cleaned: a [`LeavingLine`] is made nowhere but by cleaning one.
///
/// - `send` sends one batch, in order, and tries once; an empty batch sends nothing.
pub trait ControlPlaneLog: Send + Sync {
    fn send(&self, lines: Vec<LeavingLine>) -> impl Future<Output = Result<(), ControlPlaneLogError>> + Send;
}
