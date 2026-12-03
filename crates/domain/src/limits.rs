//! What one app process may use of its server (PRD, "Servers and placement": cgroup limits per app so one app
//! cannot starve the server; previews get tighter defaults). Memory is what placement sets aside for each
//! replica (`Need`), so an app can never use more than the scheduler made room for.

use crate::env::EnvTarget;
use crate::placement::{PREVIEW_MEMORY_MB, PRODUCTION_MEMORY_MB};

/// The most one process of an app may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppLimits {
    /// Memory, swap included: past it the kernel stops the process.
    pub memory_mb: u64,
    /// CPU time in thousandths of a core: 1000 is one whole core.
    pub cpu_millis: u32,
    /// How many processes and threads it may have at once, so a fork bomb stays inside its app.
    pub pids: u32,
}

impl AppLimits {
    pub const fn for_environment(environment: EnvTarget) -> Self {
        match environment {
            EnvTarget::Production => Self { memory_mb: PRODUCTION_MEMORY_MB, cpu_millis: 1000, pids: 1024 },
            EnvTarget::Preview => Self { memory_mb: PREVIEW_MEMORY_MB, cpu_millis: 500, pids: 256 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::Need;

    #[test]
    fn an_app_may_use_only_the_memory_placement_set_aside_for_it() {
        for environment in [EnvTarget::Production, EnvTarget::Preview] {
            assert_eq!(
                AppLimits::for_environment(environment).memory_mb,
                Need::for_environment(environment).memory_mb
            );
        }
    }

    #[test]
    fn previews_are_held_tighter_than_production_on_every_count() {
        let (production, preview) = (
            AppLimits::for_environment(EnvTarget::Production),
            AppLimits::for_environment(EnvTarget::Preview),
        );
        assert!(preview.memory_mb < production.memory_mb);
        assert!(preview.cpu_millis < production.cpu_millis);
        assert!(preview.pids < production.pids);
    }
}
