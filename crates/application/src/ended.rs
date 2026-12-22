//! The deployments a look at the build queue failed.

use weft_domain::{JobId, Revision};

/// Deployments that failed with nobody reporting it: their server went quiet on every attempt, or their prebuild
/// failed. Whoever looked is the only one to hear of it, so letting go of them unread is a warning the gates refuse. The
/// queue holds the builds that ran out until their teams are told (`Builds::let_go`): whoever looked may stop first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use = "their teams are told of them: no report will"]
pub struct Ended(pub Vec<Revision>, pub(crate) Vec<JobId>);
