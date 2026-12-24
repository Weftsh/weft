//! What a team is told of a server of its that goes back because a release broke its apps (decision 0069): what happens
//! to its servers, and which of its apps stopped answering.

use super::Rollout;
use crate::ids::{ServerId, TeamId};

/// The most apps a word names: the rest are counted.
const MOST_NAMED: usize = 5;

impl Rollout {
    /// The activity log's words for `server` of `team`, which said that `apps` of its apps stopped answering after it
    /// took the release: what happens, and why. `names` are those of them the team may read, in the order they were
    /// said; the others are in the number alone.
    pub fn broke_apps(
        &self,
        (server, team): (&ServerId, &TeamId),
        names: &[&str],
        apps: usize,
    ) -> (String, String) {
        let release = &self.version;
        let others = self.finished_at.is_none()
            && self.taken.iter().any(|(id, taken)| id != server && taken.team == *team);
        let others = match others {
            true => format!(", and so do the team's other servers on {release}"),
            false => String::new(),
        };
        let what = format!("{server} goes back to the Weft release it ran before {release}{others}");
        let have = if apps == 1 { "has" } else { "have" };
        let which = which(names, apps);
        (what, format!("{which} answered before it took {release}, and {have} not for ten minutes since"))
    }
}

/// `shop, api and docs`; with some left out, `shop, api and 3 more`; and with no name, `2 apps`.
fn which(names: &[&str], apps: usize) -> String {
    let named: Vec<&str> = names.iter().copied().take(MOST_NAMED).collect();
    let more = match apps.saturating_sub(named.len()) {
        0 => None,
        more => Some(format!("{more} more")),
    };
    match (named.split_last(), more) {
        (None, _) => format!("{apps} {}", if apps == 1 { "app" } else { "apps" }),
        (Some(_), Some(more)) => format!("{} and {more}", named.join(", ")),
        (Some((only, [])), None) => (*only).to_owned(),
        (Some((last, before)), None) => format!("{} and {last}", before.join(", ")),
    }
}

#[cfg(test)]
#[path = "rollout_told_tests.rs"]
mod tests;
