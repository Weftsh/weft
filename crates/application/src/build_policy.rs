//! How long a build may take under leases: the agent renews every third of the lease, so the wall-clock budget
//! is `(lease / 3) × max_renewals`, not `lease × max_renewals`. And what a server's claim of one comes to.

use std::time::Duration;

use weft_domain::{Job, Revision};

use crate::builds::BuildError;

/// A claim: the job handed out, if any; whether it queued a prebuild (decision 0094); and the deploys it ended with no
/// work done, as the team has no plan for them (decision 0087).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claim {
    pub job: Option<Job>,
    pub queued_ahead: bool,
    pub refused: Vec<Revision>,
}

/// A claim that came to nothing: why, and the deploys it had ended by then, which nothing says again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimFailed {
    pub refused: Vec<Revision>,
    pub error: BuildError,
}

/// How builds are leased: how long a lease lasts, how often a build is tried, how long it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildPolicy {
    pub lease: Duration,
    pub max_attempts: u32,
    /// Renewals per attempt. The agent renews every `lease / 3`, so a build may run for about
    /// `(lease / 3) × max_renewals` (60 minutes at the defaults: 30s lease, 360 renewals).
    pub max_renewals: u32,
}

impl Default for BuildPolicy {
    fn default() -> Self {
        // lease/3 renewals → 10s cadence; 360 × 10s = 60 minutes of continuous build wall-clock.
        Self { lease: Duration::from_secs(30), max_attempts: 3, max_renewals: 360 }
    }
}

impl BuildPolicy {
    /// Wall-clock time one attempt may run while the agent renews every third of the lease.
    pub fn attempt_budget(&self) -> Duration {
        self.lease.checked_div(3).unwrap_or(self.lease).saturating_mul(self.max_renewals)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_allows_an_hour_at_the_agents_renewal_cadence() {
        let policy = BuildPolicy::default();
        assert_eq!(policy.lease, Duration::from_secs(30));
        assert_eq!(policy.max_renewals, 360);
        assert!(
            policy.attempt_budget() >= Duration::from_secs(60 * 60),
            "lease/3 × max_renewals must cover 60 minutes, got {:?}",
            policy.attempt_budget()
        );
    }
}
