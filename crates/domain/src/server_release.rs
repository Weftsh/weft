//! What a server can do by the release it runs, where an earlier one gets it wrong and says nothing of it.

use crate::server::ServerRecord;

impl ServerRecord {
    /// Whether production may leave this server while the previews that run the same revision, a promoted preview, stay
    /// on it. Its agent and its router both have to tell the two apart (decision 0071), as every release after 0.1.11
    /// does: one before takes them for one app, and holds production's visitors for a stop that never comes. A router up
    /// to 0.1.10 does not say what it runs, so beside an agent of a release, one that says nothing is taken for that old.
    pub fn parts_a_promoted_preview(&self) -> bool {
        let after = |version: &str| release(version).is_none_or(|release| release > [0, 1, 11]);
        let router = self.router_version.as_deref();
        after(&self.agent_version) && router.map_or_else(|| release(&self.agent_version).is_none(), after)
    }
}

/// The release `version` names (`0.1.9`, `0.2.0-rc.1`); none for a build that is no release (`0.0.0`), which is as new as
/// this one.
fn release(version: &str) -> Option<[u64; 3]> {
    let mut numbers = version.split(['-', '+']).next()?.split('.').map(str::parse);
    let release = [numbers.next()?.ok()?, numbers.next()?.ok()?, numbers.next()?.ok()?];
    (release >= [0, 1, 0]).then_some(release)
}

#[cfg(test)]
mod tests {
    use crate::ids::{ServerId, TeamId};
    use crate::server::AgentReport;
    use crate::time::Timestamp;

    use super::*;

    #[test]
    fn parts_a_promoted_preview_once_its_agent_and_its_router_are_both_past_0_1_11() {
        let parts = |agent: &str, router: Option<&str>| {
            let report =
                AgentReport { router_version: router.map(str::to_owned), ..AgentReport::new(agent, None) };
            let (id, now) = (ServerId::parse("srv_1").unwrap(), Timestamp::from_millis(0));
            ServerRecord::new(id, TeamId::first(), &report, now).parts_a_promoted_preview()
        };
        assert!(parts("0.1.12", Some("0.1.12")) && parts("0.2.0-rc.1", Some("1.0.0")));
        assert!(parts("0.0.0", Some("0.0.0")) && parts("0.0.0", None), "no release: as new as this one");
        assert!(!parts("0.1.11", None) && !parts("0.1.2", Some("0.1.12")));
        assert!(!parts("0.1.12", Some("0.1.11")), "its router serves by the release before");
        assert!(!parts("0.1.12", None), "a router that says no release is of one before 0.1.11");
    }
}
