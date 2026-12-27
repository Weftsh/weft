//! Which servers are connected: every agent call counts as a heartbeat.

use weft_domain::{
    AgentReport, Connection, LabelError, ServerId, ServerLabel, ServerRecord, Standing, TeamId,
};
use weft_ports::{Clock, Heartbeat, ServerStore, ServerStoreError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LabelServerError {
    #[error(transparent)]
    Label(#[from] LabelError),
    #[error("no server {0} has called in: its agent must call before it can be labelled")]
    NoSuchServer(String),
    #[error(transparent)]
    Unavailable(#[from] ServerStoreError),
}

/// Why Weft's own lines were not switched on or off for a server.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendLinesError {
    /// Another team's, nobody's, or one whose agent never called: in the same words, so none tells of the others.
    #[error(
        "no server {0} of this team has called in: `weft servers list` shows those that have, and `weft servers \
         install <server>` installs Weft on one that is connected"
    )]
    NoSuchServer(String),
    #[error(
        "{0} was removed, so nothing is sent from it: connect it again with `weft servers connect <host>` first"
    )]
    Removed(String),
    #[error(transparent)]
    Unavailable(#[from] ServerStoreError),
}

#[derive(Debug)]
pub struct Servers<'a, S, C: ?Sized> {
    pub store: &'a S,
    pub clock: &'a C,
}

impl<S: ServerStore, C: Clock + ?Sized> Servers<'_, S, C> {
    /// Records that `server`'s agent, acting for `team`, called, and what it said of its server: whether that was its
    /// first call, or the server is another team's, and nothing was recorded.
    pub async fn heartbeat(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
    ) -> Result<Heartbeat, ServerStoreError> {
        self.store.called(server, team, report, self.clock.now()).await
    }

    /// Sets what `server` takes (`prod`, `preview`, `build`, comma or space separated): placement puts
    /// production apps only on `prod` servers and previews only on `preview` ones (decision 0024).
    pub async fn label(&self, team: &TeamId, server: &str, labels: &str) -> Result<(), LabelServerError> {
        let labels = ServerLabel::parse_set(labels)?;
        let id = ServerId::parse(server).map_err(|_| LabelServerError::NoSuchServer(server.to_owned()))?;
        if self.store.label(team, &id, labels).await? {
            Ok(())
        } else {
            Err(LabelServerError::NoSuchServer(server.to_owned()))
        }
    }

    /// Switches whether Weft's own lines may be taken from `server` (decision 0939). One that was removed is off for good:
    /// `off` is so already, and `on` is refused.
    pub async fn send_lines(&self, team: &TeamId, server: &str, on: bool) -> Result<(), SendLinesError> {
        let missing = || SendLinesError::NoSuchServer(server.to_owned());
        let id = ServerId::parse(server).map_err(|_| missing())?;
        if self.store.send_lines(team, &id, on).await? {
            return Ok(());
        }
        let servers = self.store.list(team).await?;
        let removed = servers.iter().any(|s| s.id == id && s.standing == Standing::Retired);
        match (removed, on) {
            (true, false) => Ok(()),
            (true, true) => Err(SendLinesError::Removed(server.to_owned())),
            (false, _) => Err(missing()),
        }
    }

    /// Every one of a team's servers with whether it is online now.
    pub async fn list(&self, team: &TeamId) -> Result<Vec<(ServerRecord, Connection)>, ServerStoreError> {
        let now = self.clock.now();
        Ok(self
            .store
            .list(team)
            .await?
            .into_iter()
            .map(|r| {
                let c = r.connection(now);
                (r, c)
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use weft_adapter_fakes::{ManualClock, MemoryServers};
    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn shows_a_server_online_while_its_agent_calls_and_offline_after() {
        let (store, clock, team) = (MemoryServers::default(), ManualClock::at(0), TeamId::first());
        let servers = Servers { store: &store, clock: &clock };
        let id = ServerId::parse("srv_1").unwrap();
        let call = || block_on(servers.heartbeat(&id, &team, &AgentReport::new("0.1.0", None))).unwrap();
        assert_eq!([call(), call()], [Heartbeat::First, Heartbeat::Again]);
        assert_eq!(block_on(servers.list(&team)).unwrap()[0].1, Connection::Online);
        clock.advance(Duration::from_secs(61));
        assert_eq!(block_on(servers.list(&team)).unwrap()[0].1, Connection::Offline);
    }

    #[test]
    fn labels_a_server_that_called_in_with_what_placement_reads() {
        let (store, clock, team) = (MemoryServers::default(), ManualClock::at(0), TeamId::first());
        let servers = Servers { store: &store, clock: &clock };
        block_on(servers.heartbeat(
            &ServerId::parse("srv_1").unwrap(),
            &team,
            &AgentReport::new("0.1.0", None),
        ))
        .unwrap();
        block_on(servers.label(&team, "srv_1", "prod build")).unwrap();
        assert_eq!(block_on(servers.list(&team)).unwrap()[0].0.labels.len(), 2);
        let unknown = block_on(servers.label(&team, "srv_1", "gpu"));
        assert_eq!(unknown, Err(LabelServerError::Label(LabelError("gpu".to_owned()))));
        let missing = block_on(servers.label(&team, "srv_9", "prod"));
        assert_eq!(missing, Err(LabelServerError::NoSuchServer("srv_9".to_owned())));
        let theirs = block_on(servers.label(&TeamId::parse("team_other").unwrap(), "srv_1", "preview"));
        assert_eq!(theirs, Err(LabelServerError::NoSuchServer("srv_1".to_owned())), "another team's server");
    }

    #[test]
    fn takes_weft_s_own_lines_from_a_server_only_while_its_team_says_so_and_never_once_it_is_removed() {
        let (store, clock, team) = (MemoryServers::default(), ManualClock::at(0), TeamId::first());
        let servers = Servers { store: &store, clock: &clock };
        let id = ServerId::parse("srv_1").unwrap();
        block_on(servers.heartbeat(&id, &team, &AgentReport::new("0.1.0", None))).unwrap();
        let sending = || block_on(store.sending_lines(&team)).unwrap().contains(&id);
        assert!(!sending(), "until somebody says so");
        for on in [true, true, false, false, true] {
            block_on(servers.send_lines(&team, "srv_1", on)).unwrap();
            assert_eq!(sending(), on);
        }
        let other = TeamId::parse("team_other").unwrap();
        for on in [true, false] {
            for (team, server) in [(&team, "srv_9"), (&team, "no server"), (&other, "srv_1")] {
                let refused = block_on(servers.send_lines(team, server, on));
                assert_eq!(refused, Err(SendLinesError::NoSuchServer(server.to_owned())));
            }
        }
        assert!(sending(), "another team changed nothing");
        assert!(block_on(store.stand(&id, Standing::Active, Standing::Draining, false)).unwrap());
        assert!(block_on(store.retire(&id)).unwrap());
        let again = block_on(servers.send_lines(&team, "srv_1", true));
        assert_eq!(again, Err(SendLinesError::Removed("srv_1".to_owned())));
        assert!(!sending());
        assert_eq!(block_on(servers.send_lines(&team, "srv_1", false)), Ok(()), "it is off already");
    }

    #[test]
    fn refuses_an_agent_of_another_team_naming_a_server_it_does_not_own() {
        let (store, clock, team) = (MemoryServers::default(), ManualClock::at(0), TeamId::first());
        let servers = Servers { store: &store, clock: &clock };
        let id = ServerId::parse("srv_1").unwrap();
        block_on(servers.heartbeat(&id, &team, &AgentReport::new("0.1.0", Some(1024)))).unwrap();
        let other = TeamId::parse("team_other").unwrap();
        let theirs = block_on(servers.heartbeat(&id, &other, &AgentReport::new("6.6.6", None))).unwrap();
        assert_eq!(theirs, Heartbeat::AnotherTeams);
        assert!(block_on(servers.list(&other)).unwrap().is_empty());
        assert_eq!(block_on(servers.list(&team)).unwrap()[0].0.agent_version, "0.1.0");
    }
}
