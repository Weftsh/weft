//! What a server asks about the builds it holds and does not use (decisions 0258 and 0271): which of them are gone, their preview
//! removed and production neither serving them nor able to go back to them. The server deletes those, and those alone.
//! One that is not its team's, or that there is not, is left out of the answer without a word.

use serde::{Deserialize, Serialize};

use crate::agent::MOST_NAMED;
use crate::bounded::{First, Name};
use crate::operations::Method;

/// Where a server asks which of its builds are gone.
pub const GONE_BUILDS_ROUTE: (Method, &str) = (Method::Post, "/v1/agent/builds/gone");

/// A build a server holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HeldBuild {
    pub project: Name,
    pub revision: Name,
}

/// Builds a server holds and does not use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldBuilds {
    pub server: Name,
    /// Those past the most are read over, so they are not among those that are gone.
    pub builds: First<HeldBuild, MOST_NAMED>,
}

/// Those of them that are gone, for good: they may be deleted some time after this was said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoneBuilds {
    pub gone: Vec<HeldBuild>,
}
