//! How long a build may take under leases: the agent renews every third of the lease, so the wall-clock budget
//! is `(lease / 3) × max_renewals`, not `lease × max_renewals`. And what a server's claim of one comes to.

use std::time::Duration;

use weft_domain::Job;

/// A claim: the job handed out, if any, with what became of its prebuild (decision 0094), and what it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claim {
    pub job: Option<Job>,
    /// Whether it queued a prebuild.
    pub queued_ahead: bool,
    /// Whether an app with no server still waited once this job was handed out, which the team's other servers should
    /// hear of (decision 0247). Never with no job: a claim that hands out nothing wakes nobody for it.
    pub new_app_waits: bool,
    /// Whether a deploy of an app of this server still waited once this job was handed out, which another of the team's
    /// servers may build ahead now that this one is at work (decision 0094). They should hear of it too.
    pub deploy_waits: bool,
    /// Whether a build server built the job's deploy already, its release command run.
    pub built_ahead: bool,
    /// The deployments it failed.
    pub ended: crate::Ended,
    /// The spreads that the memory of a deploy changed or ended, whose servers should hear of it (decision 1028).
    pub spreads: Vec<crate::builds_figures::SpreadChanged>,
}

/// A claim that failed on its way, and what it had changed by then for the team's other servers.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct ClaimFailed {
    pub error: crate::BuildError,
    /// As in `Claim`: those stand, and no later claim changes them again.
    pub spreads: Vec<crate::builds_figures::SpreadChanged>,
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
