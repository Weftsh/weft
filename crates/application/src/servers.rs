//! Which servers are connected: every agent call counts as a heartbeat.

use weft_domain::{AgentReport, Connection, LabelError, ServerId, ServerLabel, ServerRecord, TeamId};
use weft_ports::{Clock, ServerStore, ServerStoreError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LabelServerError {
    #[error(transparent)]
    Label(#[from] LabelError),
    #[error("no server {0} has called in: its agent must call before it can be labelled")]
    NoSuchServer(String),
    #[error(transparent)]
    Unavailable(#[from] ServerStoreError),
}

#[derive(Debug)]
pub struct Servers<'a, S, C: ?Sized> {
    pub store: &'a S,
    pub clock: &'a C,
}

impl<S: ServerStore, C: Clock + ?Sized> Servers<'_, S, C> {
    /// Records that `server`'s agent, acting for `team`, called, and what it said of its server. `false`: the
    /// server is another team's, and nothing was recorded.
    pub async fn heartbeat(
        &self,
        server: &ServerId,
        team: &TeamId,
        report: &AgentReport,
    ) -> Result<bool, ServerStoreError> {
        self.store.seen(server, team, report, self.clock.now()).await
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
        assert!(
            block_on(servers.heartbeat(
                &ServerId::parse("srv_1").unwrap(),
                &team,
                &AgentReport::new("0.1.0", None)
            ))
            .unwrap()
        );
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
    fn refuses_an_agent_of_another_team_naming_a_server_it_does_not_own() {
        let (store, clock, team) = (MemoryServers::default(), ManualClock::at(0), TeamId::first());
        let servers = Servers { store: &store, clock: &clock };
        let id = ServerId::parse("srv_1").unwrap();
        assert!(block_on(servers.heartbeat(&id, &team, &AgentReport::new("0.1.0", Some(1024)))).unwrap());
        let other = TeamId::parse("team_other").unwrap();
        assert!(!block_on(servers.heartbeat(&id, &other, &AgentReport::new("6.6.6", None))).unwrap());
        assert!(block_on(servers.list(&other)).unwrap().is_empty());
        assert_eq!(block_on(servers.list(&team)).unwrap()[0].0.agent_version, "0.1.0");
    }
}
