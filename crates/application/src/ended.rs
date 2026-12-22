//! The deployments a look at the build queue failed.

use weft_domain::Revision;

/// Deployments that failed with nobody reporting it: their server went quiet on every attempt, or their prebuild
/// failed. Whoever looked is the only one to hear of it, so letting go of them unread is a warning the gates refuse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use = "their teams are told of them: no report will"]
pub struct Ended(pub Vec<Revision>);
