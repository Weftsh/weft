//! Team and project alert preferences for uptime mail (decision 0197).

use std::time::Duration;

use crate::alert_fatigue::{DEFAULT_DOWNTIME_ALERT_DELAY, clamp_downtime_delay};
use crate::project::Project;

/// A team's defaults for uptime alert mail: delay before a down is mailed, and whether deploys pause mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamAlertSettings {
    /// Continuous downtime before a production-down mail is due.
    pub downtime_alert_delay: Duration,
    /// When true, down/recovery mail waits out builds and a short post-promotion grace.
    pub pause_alerts_during_deploy: bool,
}

impl Default for TeamAlertSettings {
    fn default() -> Self {
        Self { downtime_alert_delay: DEFAULT_DOWNTIME_ALERT_DELAY, pause_alerts_during_deploy: true }
    }
}

impl TeamAlertSettings {
    /// Settings from stored seconds and the pause flag, clamped to the allowed delay range.
    pub fn from_stored(delay_seconds: u64, pause_alerts_during_deploy: bool) -> Self {
        Self { downtime_alert_delay: clamp_downtime_delay(delay_seconds), pause_alerts_during_deploy }
    }

    pub fn downtime_alert_delay_seconds(&self) -> u64 {
        self.downtime_alert_delay.as_secs()
    }
}

/// Resolved prefs for one project's uptime mail: team defaults with project overrides applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAlertPrefs {
    pub downtime_alert_delay: Duration,
    pub pause_alerts_during_deploy: bool,
    pub uptime_alerts_enabled: bool,
    pub uptime_recovery_alerts: bool,
}

/// Project overrides on top of `team` defaults.
pub fn resolve_alert_prefs(team: &TeamAlertSettings, project: &Project) -> ResolvedAlertPrefs {
    ResolvedAlertPrefs {
        downtime_alert_delay: project
            .downtime_alert_delay_seconds
            .map(|seconds| clamp_downtime_delay(u64::from(seconds)))
            .unwrap_or(team.downtime_alert_delay),
        pause_alerts_during_deploy: project
            .pause_alerts_during_deploy
            .unwrap_or(team.pause_alerts_during_deploy),
        uptime_alerts_enabled: project.uptime_alerts_enabled,
        uptime_recovery_alerts: project.uptime_recovery_alerts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ProjectId, TeamId};
    use crate::names::ProjectSlug;
    use crate::project::{Project, RepoRef};
    use crate::time::Timestamp;

    fn project() -> Project {
        Project {
            id: ProjectId::parse("prj_1").unwrap(),
            team: TeamId::parse("team_a").unwrap(),
            name: ProjectSlug::parse("shop").unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            access: crate::access::AccessPolicy::default(),
            freeze: crate::freeze::FreezePolicy::default(),
            memory: crate::placement::MemoryFigures::default(),
            firewall: crate::firewall::Firewall::default(),
            production_branch: "main".to_owned(),
            branch_previews_enabled: true,
            auto_deploy: true,
            deploy_paths: Default::default(),
            worker_only: false,
            uptime_alerts_enabled: true,
            uptime_recovery_alerts: true,
            downtime_alert_delay_seconds: None,
            pause_alerts_during_deploy: None,
            build: Default::default(),
            imported_from: None,
            stopped: None,
            stops: 0,
            created_at: Timestamp::from_millis(0),
        }
    }

    #[test]
    fn inherits_team_defaults_when_project_leaves_overrides_unset() {
        let team = TeamAlertSettings::from_stored(600, false);
        let prefs = resolve_alert_prefs(&team, &project());
        assert_eq!(prefs.downtime_alert_delay, Duration::from_secs(600));
        assert!(!prefs.pause_alerts_during_deploy);
        assert!(prefs.uptime_alerts_enabled);
        assert!(prefs.uptime_recovery_alerts);
    }

    #[test]
    fn project_overrides_win_and_delays_are_clamped() {
        let mut shop = project();
        shop.downtime_alert_delay_seconds = Some(9_999);
        shop.pause_alerts_during_deploy = Some(true);
        shop.uptime_recovery_alerts = false;
        let prefs = resolve_alert_prefs(&TeamAlertSettings::default(), &shop);
        assert_eq!(prefs.downtime_alert_delay, crate::MAX_DOWNTIME_ALERT_DELAY);
        assert!(prefs.pause_alerts_during_deploy);
        assert!(!prefs.uptime_recovery_alerts);
    }
}
