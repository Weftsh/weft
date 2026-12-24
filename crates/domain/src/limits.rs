//! What one app process may use of its server (PRD, "Servers and placement": cgroup limits per app so one app
//! cannot starve the server; previews get tighter defaults). Memory is what placement sets aside for each
//! replica (`Need`), so an app can never use more than the scheduler made room for. A build is held too, more
//! loosely (`AppLimits::BUILD`): a framework's build needs more than the app it makes, but one that runs away, or
//! was written to, still cannot take the whole server.

use std::num::NonZeroU64;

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
    /// What each of a build's commands may use: room for a large framework's build (Next.js wants about two
    /// gigabytes, and as many cores as it can get), with a ceiling on each count.
    pub const BUILD: Self = Self { memory_mb: 3072, cpu_millis: 2000, pids: 4096 };

    pub const fn for_environment(environment: EnvTarget) -> Self {
        match environment {
            EnvTarget::Production => Self { memory_mb: PRODUCTION_MEMORY_MB, cpu_millis: 1000, pids: 1024 },
            EnvTarget::Preview => Self { memory_mb: PREVIEW_MEMORY_MB, cpu_millis: 500, pids: 256 },
        }
    }

    /// `environment`'s, with the memory an app was given there (decision 0257), or what every app of it gets.
    pub fn with_memory(environment: EnvTarget, memory_mb: Option<NonZeroU64>) -> Self {
        let all = Self::for_environment(environment);
        Self { memory_mb: memory_mb.map_or(all.memory_mb, NonZeroU64::get), ..all }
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
    fn an_app_with_a_figure_of_its_own_differs_from_the_others_in_memory_alone() {
        for environment in [EnvTarget::Production, EnvTarget::Preview] {
            let all = AppLimits::for_environment(environment);
            assert_eq!(AppLimits::with_memory(environment, None), all);
            let own = AppLimits::with_memory(environment, NonZeroU64::new(128));
            assert_eq!(own, AppLimits { memory_mb: 128, ..all });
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

    #[test]
    fn a_build_may_use_more_than_a_production_app_on_every_count_but_not_without_bound() {
        let production = AppLimits::for_environment(EnvTarget::Production);
        let build = AppLimits::BUILD;
        assert!(build.memory_mb > production.memory_mb && build.memory_mb <= 4096);
        assert!(build.cpu_millis > production.cpu_millis && build.cpu_millis <= 4000);
        assert!(build.pids > production.pids && build.pids <= 8192);
    }
}
