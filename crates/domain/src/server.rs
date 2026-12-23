//! Servers as the control plane sees them: what their agent last told it, and when.

use std::collections::BTreeSet;
use std::time::Duration;
// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::IpAddr;

use crate::bucket_away::BucketAway;
use crate::connect::Arch;
use crate::failover::Unanswered;
use crate::held::Held;
use crate::ids::{ServerId, TeamId};
use crate::placement::ServerLabel;
use crate::time::Timestamp;
use crate::uptime::in_minutes;

/// A server whose agent has not called for this long counts as offline. An agent's claim, held for at most
/// twenty seconds, comes again as soon as it is answered (decision 0043).
pub const OFFLINE_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRecord {
    pub id: ServerId,
    /// The team whose server it is (decision 0041): only its apps are placed there, built there and routed
    /// there, and only its members see it.
    pub team: TeamId,
    /// The agent's version, as it reported it.
    pub agent_version: String,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    /// The server's memory, as its agent last said; `None` from an agent that cannot tell.
    pub memory_mb: Option<u64>,
    /// Its processors, as its agent last said (decision 0093); `None` from an agent that cannot tell.
    pub cpus: Option<u32>,
    /// Its processor's kind, as its agent last said (decision 0094); `None` when it said none Weft knows.
    pub arch: Option<Arch>,
    /// Where it is reached, as its agent last said: where DNS points its apps' names (decision 0050).
    pub address: Option<IpAddr>,
    /// Whether apps may be placed on it (decision 0025). Its agent's calls never change this.
    pub standing: Standing,
    /// What it takes: `prod`, `preview`, `build`. Every one until the team says otherwise.
    pub labels: BTreeSet<ServerLabel>,
    /// Whether its agent said, when it last called, that it can take a release itself (decision 0069).
    pub updates_itself: bool,
    /// Whether its agent said, when it last called, that its router has stopped answering (decision 0086).
    pub router_down: bool,
    /// Whether its agent said, when it last called, that its server can add an edge address to itself (decision
    /// 0086): the root unit that does it is installed.
    pub edge_ready: bool,
    /// The edge address its router passes for, as its agent last said (decision 0086); `None` when it said none.
    pub edge_address: Option<IpAddr>,
    /// Whether its agent said, when it last called, that it builds for other servers (decision 0094): it takes a
    /// prebuild, keeps the build in the team's bucket and runs nothing of it.
    pub builds_ahead: bool,
    /// Whether its agent said, when it last called, that it runs apps as plain processes (decision 0167): in no
    /// container and no network of their own, so no private network reaches them and they reach every port on the
    /// server.
    pub plain_processes: bool,
    /// Whether its agent said, when it last called, that it takes spreads (decision 0178): it starts a production's
    /// web processes for visitors alone, with none of its crons, workers or release command. Only such a server is
    /// spread to.
    pub takes_spreads: bool,
    /// The public half of its router's own key (`ed25519:<hex>`), as its agent last said (decision 0167): the team's
    /// other routers pin it in the channel that carries calls between their apps. `None` from an agent that does not
    /// say, whose server no call reaches from another.
    pub router_key: Option<String>,
    /// The release its router runs, as its agent last said (decision 0115); `None` when nobody said.
    pub router_version: Option<String>,
    /// Since when it has said where it is and its router's key (decision 0167).
    pub held: Held,
    /// Its team was last told it went offline (decision 0074), its agent having last called then; `None` while the
    /// team was last told it is online, or told nothing. Only the store's compare-and-sets change it.
    pub offline_since: Option<Timestamp>,
    /// The team's bucket has not answered it (decision 0169): since its agent's first call that said so, by the
    /// control plane's clock, and why, as its last call said. `None` once a call does not say so.
    pub bucket_away: Option<BucketAway>,
}

/// What an agent says of its server each time it calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReport {
    pub agent_version: String,
    /// The server's memory; `None` from an agent that cannot tell.
    pub memory_mb: Option<u64>,
    /// The server's processors; `None` from an agent that cannot tell.
    pub cpus: Option<u32>,
    /// The kind of the server's processor; `None` from an agent that says none Weft knows.
    pub arch: Option<Arch>,
    /// The server's public address; `None` from an agent that cannot tell.
    pub address: Option<IpAddr>,
    /// Whether the agent can take a release itself (decision 0069): built with Weft's release key, and run from
    /// the releases folder. An agent that cannot is moved by installing it again.
    pub updates_itself: bool,
    /// Whether its router has stopped answering: it has not written its load report for 15 s (decision 0086). An
    /// agent that does not say is taken to have a router that answers.
    pub router_down: bool,
    /// Whether the server can add an edge address to itself (decision 0086).
    pub edge_ready: bool,
    /// The edge address in its router's table; `None` with no part in the edge, or from an agent that does not say.
    pub edge_address: Option<IpAddr>,
    /// Whether the agent builds for other servers (decision 0094).
    pub builds_ahead: bool,
    /// Whether the agent runs apps as plain processes (decision 0167). An agent that does not say is taken to run
    /// them in containers.
    pub plain_processes: bool,
    /// Whether the agent takes spreads (decision 0178). An agent that does not say takes none.
    pub takes_spreads: bool,
    /// The public half of its router's key (decision 0167); `None` from an agent that does not say.
    pub router_key: Option<String>,
    /// The release its router runs; `None` from an agent or a router that does not say.
    pub router_version: Option<String>,
    /// Why the team's bucket does not answer it (decision 0169), while that is so; `None` when it answers, or the
    /// agent does not say.
    pub bucket_away: Option<String>,
}

impl AgentReport {
    /// An agent that says its version and memory, not its processors nor where it is, and that it cannot update
    /// itself.
    pub fn new(agent_version: &str, memory_mb: Option<u64>) -> Self {
        Self {
            agent_version: agent_version.to_owned(),
            memory_mb,
            cpus: None,
            arch: None,
            address: None,
            updates_itself: false,
            router_down: false,
            edge_ready: false,
            edge_address: None,
            builds_ahead: false,
            plain_processes: false,
            takes_spreads: false,
            router_key: None,
            router_version: None,
            bucket_away: None,
        }
    }
}

/// Where a server stands in the pool, as the autoscaler (or a person removing it) leaves it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    /// Takes new apps.
    #[default]
    Active,
    /// Takes no new apps, on its way out.
    Draining,
    /// Out of the pool for good: it ran no apps when it was retired, and is destroyed, or being destroyed.
    Retired,
}

impl Standing {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Draining => "draining",
            Self::Retired => "retired",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Active, Self::Draining, Self::Retired].into_iter().find(|s| s.as_str() == text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Online,
    /// Its apps keep serving; deploys to it wait until it is back.
    Offline,
}

impl ServerRecord {
    /// `id`, one of `team`'s servers, as its agent's first call at `at` leaves it: active, taking every kind of app,
    /// with what `report` says, its bucket answering it, and nothing told of it yet.
    pub fn new(id: ServerId, team: TeamId, report: &AgentReport, at: Timestamp) -> Self {
        Self {
            id,
            team,
            agent_version: report.agent_version.clone(),
            first_seen: at,
            last_seen: at,
            memory_mb: report.memory_mb,
            cpus: report.cpus,
            arch: report.arch,
            address: report.address,
            standing: Standing::Active,
            labels: ServerLabel::every(),
            updates_itself: report.updates_itself,
            router_down: report.router_down,
            edge_ready: report.edge_ready,
            edge_address: report.edge_address,
            builds_ahead: report.builds_ahead,
            plain_processes: report.plain_processes,
            takes_spreads: report.takes_spreads,
            router_key: report.router_key.clone(),
            router_version: report.router_version.clone(),
            held: Held::first(report, at),
            offline_since: None,
            bucket_away: None,
        }
    }

    /// The release its router runs, where it is not its agent's: a router moves to its agent's release by itself, and
    /// serves on by the one it runs while it cannot (decision 0115).
    pub fn router_apart(&self) -> Option<&str> {
        self.router_version.as_deref().filter(|version| *version != self.agent_version)
    }

    pub fn connection(&self, now: Timestamp) -> Connection {
        if now.since(self.last_seen) < OFFLINE_AFTER { Connection::Online } else { Connection::Offline }
    }

    /// What its team is to be told of it now (decision 0074), if what it was last told is no longer so. A retired
    /// server is out of the pool: its going quiet is no news. One told offline is back only once its agent has called
    /// since the call it was told offline after: a failover tells it offline before its minute is up (decision 0177).
    pub fn to_tell(&self, now: Timestamp) -> Option<Tell> {
        match (self.connection(now), self.offline_since) {
            (Connection::Offline, None) if self.standing != Standing::Retired => Some(Tell::WentOffline),
            (Connection::Online, Some(since)) if self.last_seen > since => Some(Tell::CameBack),
            _ => None,
        }
    }
}

/// A change in a server's connection its team is told of, once (decision 0074, `specs/tla/ServerOffline.tla`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tell {
    WentOffline,
    CameBack,
}

/// What became of an offline server's apps when its team is told it went offline (decision 0177).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfflineApps {
    /// Its router still answers: only cut off from the control plane, it serves its apps as they were.
    Serving,
    /// Its router was not reached, for this reason, and apps are still placed on it: no other server of the team has
    /// taken them.
    Waiting(Unanswered),
    /// Its router was not reached, for this reason, and nothing is placed on it: what it ran was started on the team's
    /// other servers.
    StartedElsewhere(Unanswered),
}

/// The activity log's words for `server` going offline, its agent having last called at `last_call`, and what
/// became of its apps: what happened, and why.
pub fn went_offline(
    server: &ServerId,
    last_call: Timestamp,
    now: Timestamp,
    apps: OfflineApps,
) -> (String, String) {
    let quiet = format!("its agent has not called for {}", how_long(now.since(last_call)));
    match apps {
        OfflineApps::Serving => (
            format!(
                "{server} went offline: its apps keep serving as they were, and deploys to it wait until it is back"
            ),
            quiet,
        ),
        OfflineApps::Waiting(unanswered) => (
            format!(
                "{server} went offline and its router was not reached: its apps stay on it until it is back, or \
                 until another of the team's servers takes them"
            ),
            format!("{quiet}; {}", unanswered.reason()),
        ),
        OfflineApps::StartedElsewhere(unanswered) => (
            format!(
                "{server} went offline and its router was not reached: any apps it ran were started again on the \
                 team's other servers"
            ),
            format!("{quiet}; {}", unanswered.reason()),
        ),
    }
}

/// The activity log's words for `server` coming back, its team told at `since` that it went offline.
pub fn came_back(server: &ServerId, since: Timestamp, now: Timestamp) -> (String, String) {
    (
        format!("{server} is back online after {}", how_long(now.since(since))),
        "its agent is calling again".to_owned(),
    )
}

/// How long a server was quiet, in words: under a minute in seconds, since a failover tells of a server half a minute
/// quiet, and in whole minutes after that.
fn how_long(quiet: Duration) -> String {
    if quiet < OFFLINE_AFTER { format!("{} s", quiet.as_secs()) } else { in_minutes(quiet) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An active server whose agent last called at 10 s, its bucket answering.
    fn called_at_ten_seconds() -> ServerRecord {
        let report = AgentReport::new("0.1.0", None);
        let mut record = ServerRecord::new(
            ServerId::parse("srv_1").unwrap(),
            crate::ids::TeamId::first(),
            &report,
            Timestamp::from_millis(0),
        );
        record.last_seen = Timestamp::from_millis(10_000);
        record
    }

    #[test]
    fn goes_offline_when_its_agent_stops_calling() {
        let record = called_at_ten_seconds();
        assert_eq!(record.connection(Timestamp::from_millis(69_999)), Connection::Online);
        assert_eq!(record.connection(Timestamp::from_millis(70_000)), Connection::Offline);
    }

    #[test]
    fn tells_its_team_once_it_goes_offline_and_once_it_is_back() {
        let at = Timestamp::from_millis;
        let record = called_at_ten_seconds();
        assert_eq!(record.to_tell(at(69_999)), None, "still online");
        assert_eq!(record.to_tell(at(70_000)), Some(Tell::WentOffline));
        let told = ServerRecord { offline_since: Some(at(10_000)), ..record.clone() };
        assert_eq!(told.to_tell(at(70_000)), None, "told already");
        let back = ServerRecord { last_seen: at(700_000), ..told };
        assert_eq!(back.to_tell(at(700_001)), Some(Tell::CameBack));
        let retired = ServerRecord { standing: Standing::Retired, ..record.clone() };
        assert_eq!(retired.to_tell(at(70_000)), None, "a retired server's going quiet is no news");
        let draining = ServerRecord { standing: Standing::Draining, ..record };
        assert_eq!(draining.to_tell(at(70_000)), Some(Tell::WentOffline), "its apps are still there");
    }

    /// A server its failover told offline before its minute was up is not back until its agent calls again: its
    /// minute alone says nothing (decision 0177, `specs/tla/ServerOffline.tla`, `must-fail-minute`).
    #[test]
    fn is_not_back_until_its_agent_calls_again() {
        let at = Timestamp::from_millis;
        let told = ServerRecord { offline_since: Some(at(10_000)), ..called_at_ten_seconds() };
        assert_eq!(told.to_tell(at(45_000)), None, "told offline by its failover, it has not called since");
        let called = ServerRecord { last_seen: at(50_000), ..told };
        assert_eq!(called.to_tell(at(50_001)), Some(Tell::CameBack));
    }

    /// A router that cannot move to its agent's release serves on by the one it runs: only that is worth a word.
    #[test]
    fn says_what_its_router_runs_where_it_is_not_its_agents_release() {
        let runs = |version: Option<&str>| {
            let router_version = version.map(str::to_owned);
            ServerRecord { router_version, ..called_at_ten_seconds() }
        };
        assert_eq!(runs(Some("0.0.9")).router_apart(), Some("0.0.9"));
        assert_eq!(runs(Some("0.1.0")).router_apart(), None);
        assert_eq!(runs(None).router_apart(), None, "nobody said");
    }

    #[test]
    fn says_what_going_offline_means_for_its_apps_and_how_long_it_was_gone() {
        let id = ServerId::parse("srv_1").unwrap();
        let at = Timestamp::from_millis;
        assert_eq!(
            went_offline(&id, at(0), at(185_000), OfflineApps::Serving),
            (
                "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back"
                    .to_owned(),
                "its agent has not called for 3 minutes".to_owned()
            )
        );
        let refused = Unanswered::Failed("connection refused".to_owned());
        assert_eq!(
            went_offline(&id, at(0), at(60_000), OfflineApps::Waiting(refused)),
            (
                "srv_1 went offline and its router was not reached: its apps stay on it until it is back, or until \
                 another of the team's servers takes them"
                    .to_owned(),
                "its agent has not called for 1 minute; connection refused".to_owned()
            )
        );
        assert_eq!(
            went_offline(&id, at(0), at(60_000), OfflineApps::StartedElsewhere(Unanswered::NoAddress)),
            (
                "srv_1 went offline and its router was not reached: any apps it ran were started again on the \
                 team's other servers"
                    .to_owned(),
                "its agent has not called for 1 minute; it never said where its router is reached".to_owned()
            )
        );
        assert_eq!(
            came_back(&id, at(0), at(720_000)),
            ("srv_1 is back online after 12 minutes".to_owned(), "its agent is calling again".to_owned())
        );
    }

    /// A failover tells its team the server went offline as soon as half a minute (decision 0177): under a minute is
    /// said in seconds, never rounded up to a minute it was not.
    #[test]
    fn says_in_seconds_how_long_it_was_gone_under_a_minute() {
        let id = ServerId::parse("srv_1").unwrap();
        let at = Timestamp::from_millis;
        let (_, why) =
            went_offline(&id, at(10_000), at(47_000), OfflineApps::StartedElsewhere(Unanswered::NoAddress));
        assert_eq!(why, "its agent has not called for 37 s; it never said where its router is reached");
        let (what, _) = came_back(&id, at(10_000), at(57_400));
        assert_eq!(what, "srv_1 is back online after 47 s");
    }
}
