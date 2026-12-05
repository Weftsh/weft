//! The activity log (PRD: "Every scaling action and its reason is in the activity log and audit trail"):
//! what the platform did on its own, or would have done, and why.

use crate::ids::TeamId;
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// The team whose log it is in (decision 0041).
    pub team: TeamId,
    pub at: Timestamp,
    /// Who acted: `autoscaler`.
    pub by: String,
    /// What was done, or would have been: `added srv_x in hetzner`.
    pub what: String,
    /// Why, with the figures that decided it.
    pub why: String,
    /// Whether it was done; `false` for what a dry run would have done, or what was held back.
    pub done: bool,
}

impl Activity {
    /// Whether the entry names `server`, in what was done or why, as a whole id: `srv_1` is not named by an entry about
    /// `srv_10`, nor by one about `srv_1x`. What a diagnosis of the server carries (decision 0081).
    pub fn names(&self, server: &str) -> bool {
        !server.is_empty() && (names_in(&self.what, server) || names_in(&self.why, server))
    }
}

/// Whether `text` holds `id` with nothing an id is made of (a letter, digit, `_` or `-`) just before or after it.
fn names_in(text: &str, id: &str) -> bool {
    let part_of_an_id = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    text.match_indices(id).any(|(at, _)| {
        let before = text.get(..at).and_then(|t| t.chars().next_back());
        let after = text.get(at + id.len()..).and_then(|t| t.chars().next());
        !before.is_some_and(part_of_an_id) && !after.is_some_and(part_of_an_id)
    })
}

#[cfg(test)]
mod tests {
    use super::Activity;
    use crate::ids::TeamId;
    use crate::time::Timestamp;

    fn entry(what: &str, why: &str) -> Activity {
        Activity {
            team: TeamId::parse("team_1").unwrap(),
            at: Timestamp::from_millis(0),
            by: "weft".to_owned(),
            what: what.to_owned(),
            why: why.to_owned(),
            done: true,
        }
    }

    #[test]
    fn names_a_server_in_what_was_done_or_why() {
        assert!(entry("srv_1 went offline: its apps keep serving", "").names("srv_1"));
        assert!(entry("servers.label /v1/servers/srv_1/labels", "").names("srv_1"));
        assert!(entry("moved shop", "srv_1 was draining").names("srv_1"));
        assert!(entry("added srv_1 in hetzner", "").names("srv_1"));
    }

    #[test]
    fn does_not_take_another_server_whose_id_begins_the_same_for_it() {
        assert!(!entry("srv_10 went offline", "").names("srv_1"));
        assert!(!entry("servers.label /v1/servers/srv_1x/labels", "").names("srv_1"));
        assert!(!entry("xsrv_1 went offline", "").names("srv_1"));
        assert!(!entry("srv_1-old went offline", "").names("srv_1"));
        assert!(entry("srv_10 and srv_1 went offline", "").names("srv_1"));
    }

    #[test]
    fn names_no_server_with_an_empty_id() {
        assert!(!entry("anything", "").names(""));
    }
}
