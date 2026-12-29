//! A project its team stopped (#1828), as the control plane and its servers speak of it: the routing table names it with
//! the number of its stop, and a server answers with both once nothing of the project runs there any more. The number is
//! what tells a server's word about this stop from one about an earlier stop. People are told whether it is still
//! stopping, and which servers it waits for (decision 1829).

use core::net::IpAddr;

use serde::{Deserialize, Serialize};
use weft_domain::{RevisionId, ServerId, ServerRecord, Standing, Stop, Timestamp};

use crate::bounded::Name;
use crate::{HostRoute, RouteMove};

/// A stopped project in a server's routing table (`RoutingTable::stopped`). It has no route there, so a server from
/// before this stops what it runs of it all the same, and says nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedProject {
    pub project: String,
    /// Which stop of the project this is: one more at each.
    pub number: u64,
    /// The hosts this server would serve for it if it ran. Empty for a private project, and on a server that would
    /// serve none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// Where an authority's challenges for some of `hosts` go from one of the team's servers to another, as one may land
    /// on any that their names lead to. A moved app's names stay as they are. A spread's do not last through the stop:
    /// the control plane ends it, and they stay only until it has ended and left. Empty from a control plane before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub challenges: Vec<StoppedChallenges>,
    /// The deployment that is to start the project, by its revision: the one build of it that may run meanwhile. Absent
    /// while no such deploy was asked for since the stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_with: Option<String>,
}

/// What some hosts of a stopped project keep of their routes: where an authority's challenge for them goes, as while the
/// app ran, but to a spread's servers only until the spread has ended and left. A project has few of these, whatever its
/// hosts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedChallenges {
    /// Which of `StoppedProject::hosts`, by their places there: a name may be long, and there may be hundreds.
    pub hosts: Vec<usize>,
    /// The server's part in the app's move, where it passes a challenge on to the server the app moved to or is passed
    /// one by the server it left (decision 0071).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<RouteMove>,
    /// The app's other servers, where its production spreads (decision 0178): each passes a challenge on to the others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<IpAddr>,
}

impl StoppedProject {
    /// Adds the host of `route`, which this server would serve, with where its challenges go. Every field is named: one
    /// added to a route stops this from compiling until somebody says whether a stopped app's host keeps it.
    pub fn keep(&mut self, route: HostRoute) {
        let HostRoute {
            host,
            moving,
            servers,
            // What the app is and how it runs, which a stopped one does not.
            project: _,
            revision: _,
            environment: _,
            freeze_after_seconds: _,
            spread_from: _,
            memory_mb: _,
            runs_as_production: _,
            // Read only while DNS gives no answer for a name just published, and a stopped app's are older.
            published: _,
        } = route;
        let place = self.hosts.len();
        self.hosts.push(host);
        let goes =
            |part: &RouteMove| matches!(part, RouteMove::Forwarding { .. } | RouteMove::Arrived { .. });
        let moving = moving.filter(goes);
        let servers: Vec<IpAddr> = servers.iter().map(|server| server.address).collect();
        if moving.is_none() && servers.is_empty() {
            return;
        }
        match self.challenges.iter_mut().find(|same| same.moving == moving && same.servers == servers) {
            Some(same) => same.hosts.push(place),
            None => self.challenges.push(StoppedChallenges { hosts: vec![place], moving, servers }),
        }
    }

    /// Each host whose challenges go from one server to another, with where.
    pub fn challenged(&self) -> impl Iterator<Item = (&str, &StoppedChallenges)> {
        self.challenges.iter().flat_map(|of| {
            let hosts = of.hosts.iter().filter_map(|place| self.hosts.get(*place));
            hosts.map(move |host| (host.as_str(), of))
        })
    }
}

/// A server's word that nothing of a stopped project runs there any more (`AppsReport::stopped`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EndedProject {
    #[schema(value_type = String)]
    pub project: Name,
    /// The number of the stop, as the server's routing table gave it.
    pub number: u64,
}

/// That its team stopped a project: who and when, and whether anything of it may still run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StoppedView {
    pub state: StopState,
    /// Who stopped it, as the activity log names them.
    pub by: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    /// The servers that have not said yet that nothing of it runs there, the longest silent first. Empty once it is
    /// `stopped`.
    #[serde(default)]
    pub waits_for: Vec<StopWaitsFor>,
    /// The deployment under way that starts it once it is live, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_with: Option<String>,
    /// All of it in words: "shop was stopped by octocat 3 minutes ago, and nothing of it runs".
    pub said: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StopState {
    /// Something of it may still run on a server it waits for.
    Stopping,
    /// Every server said that nothing of it runs: the same worker may start elsewhere.
    Stopped,
}

impl StopState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
        }
    }
}

/// A server that has not said yet that nothing of a stopped project runs there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StopWaitsFor {
    pub server: String,
    /// When its agent last called. Absent where that cannot be told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<u64>,
}

/// The most servers the words name: a team may have hundreds, and `waits_for` has them all.
const MOST_NAMED: usize = 3;

impl StoppedView {
    /// The `stop` of the project `name`, as it stands at `now` with the team's `servers`. A server that was removed is
    /// waited for no more; one that is silent, or not among them, may still run the project. `starts_with` is the
    /// deployment under way that is to start it.
    pub fn of(
        name: &str,
        stop: &Stop,
        servers: &[ServerRecord],
        starts_with: Option<&RevisionId>,
        now: Timestamp,
    ) -> Self {
        let mut waits_for: Vec<StopWaitsFor> =
            stop.waits.iter().filter_map(|server| waits_for(server, servers)).collect();
        waits_for.sort_by_key(|waits| waits.last_seen);
        let ago = |at: u64| ago(now.as_millis().saturating_sub(at));
        let mut said = if waits_for.is_empty() {
            format!("{name} was stopped by {} {}, and nothing of it runs", stop.by, ago(stop.at.as_millis()))
        } else {
            format!("{name} is being stopped by {}: {}", stop.by, unsaid(&waits_for, ago))
        };
        if let Some(revision) = starts_with {
            said.push_str(&format!(". It starts once deployment {revision} is live"));
        }
        Self {
            state: if waits_for.is_empty() { StopState::Stopped } else { StopState::Stopping },
            by: stop.by.clone(),
            at: stop.at.as_millis(),
            waits_for,
            starts_with: starts_with.map(ToString::to_string),
            said,
        }
    }
}

/// `server` as it is waited for, unless it was removed.
fn waits_for(server: &ServerId, servers: &[ServerRecord]) -> Option<StopWaitsFor> {
    let known = servers.iter().find(|record| record.id == *server);
    if known.is_some_and(|record| record.standing == Standing::Retired) {
        return None;
    }
    let last_seen = known.map(|record| record.last_seen.as_millis());
    Some(StopWaitsFor { server: server.to_string(), last_seen })
}

/// "web-1 has not said yet that nothing of it runs (last heard from 12 seconds ago)".
fn unsaid(waits_for: &[StopWaitsFor], ago: impl Fn(u64) -> String) -> String {
    let heard = |waits: &StopWaitsFor| {
        waits.last_seen.map_or_else(String::new, |at| format!(" (last heard from {})", ago(at)))
    };
    if let [one] = waits_for {
        return format!("{} has not said yet that nothing of it runs{}", one.server, heard(one));
    }
    let named = waits_for.iter().take(MOST_NAMED).map(|waits| format!("{}{}", waits.server, heard(waits)));
    let mut names: Vec<String> = named.collect();
    if waits_for.len() > names.len() {
        names.push(format!("{} more", waits_for.len() - names.len()));
    }
    let last = names.pop().unwrap_or_default();
    format!("{} and {last} have not said yet that nothing of it runs", names.join(", "))
}

/// "12 seconds ago", "3 minutes ago", "2 hours ago": whole units, rounded down.
fn ago(ms: u64) -> String {
    let seconds = ms / 1_000;
    let (n, unit) = match seconds {
        0 => return "just now".to_owned(),
        1..60 => (seconds, "second"),
        60..7_200 => (seconds / 60, "minute"),
        7_200..172_800 => (seconds / 3_600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") }
}

#[cfg(test)]
#[path = "stopped_tests.rs"]
mod tests;
