//! Servers as the control plane sees them: what their agent last told it, and when.

use std::time::Duration;

use std::collections::BTreeSet;
// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::IpAddr;

use crate::ids::{ServerId, TeamId};
use crate::placement::ServerLabel;
use crate::time::Timestamp;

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
    /// Where it is reached, as its agent last said: where DNS points its apps' names (decision 0050).
    pub address: Option<IpAddr>,
    /// Whether apps may be placed on it (decision 0025). Its agent's calls never change this.
    pub standing: Standing,
    /// What it takes: `prod`, `preview`, `build`. Every one until the team says otherwise.
    pub labels: BTreeSet<ServerLabel>,
}

/// What an agent says of its server each time it calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReport {
    pub agent_version: String,
    /// The server's memory; `None` from an agent that cannot tell.
    pub memory_mb: Option<u64>,
    /// The server's public address; `None` from an agent that cannot tell.
    pub address: Option<IpAddr>,
}

impl AgentReport {
    /// An agent that says its version and memory, and not where it is.
    pub fn new(agent_version: &str, memory_mb: Option<u64>) -> Self {
        Self { agent_version: agent_version.to_owned(), memory_mb, address: None }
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
    pub fn connection(&self, now: Timestamp) -> Connection {
        if now.since(self.last_seen) < OFFLINE_AFTER { Connection::Online } else { Connection::Offline }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_offline_when_its_agent_stops_calling() {
        let record = ServerRecord {
            id: ServerId::parse("srv_1").unwrap(),
            team: crate::ids::TeamId::first(),
            agent_version: "0.1.0".into(),
            first_seen: Timestamp::from_millis(0),
            last_seen: Timestamp::from_millis(10_000),
            memory_mb: None,
            address: None,
            standing: Standing::Active,
            labels: ServerLabel::every(),
        };
        assert_eq!(record.connection(Timestamp::from_millis(69_999)), Connection::Online);
        assert_eq!(record.connection(Timestamp::from_millis(70_000)), Connection::Offline);
    }
}
