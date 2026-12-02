//! Servers as the control plane sees them: what their agent last told it, and when.

use std::time::Duration;

use crate::ids::ServerId;
use crate::time::Timestamp;

/// A server whose agent has not called for this long counts as offline. Agents call every few seconds.
pub const OFFLINE_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRecord {
    pub id: ServerId,
    /// The agent's version, as it reported it.
    pub agent_version: String,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    /// The server's memory, as its agent last said; `None` from an agent that cannot tell.
    pub memory_mb: Option<u64>,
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
            agent_version: "0.1.0".into(),
            first_seen: Timestamp::from_millis(0),
            last_seen: Timestamp::from_millis(10_000),
            memory_mb: None,
        };
        assert_eq!(record.connection(Timestamp::from_millis(69_999)), Connection::Online);
        assert_eq!(record.connection(Timestamp::from_millis(70_000)), Connection::Offline);
    }
}
