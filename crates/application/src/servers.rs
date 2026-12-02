//! Which servers are connected: every agent call counts as a heartbeat.

use weft_domain::{Connection, LabelError, ServerId, ServerLabel, ServerRecord};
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
    /// Records that `server`'s agent called, running `agent_version`, on a server with `memory_mb` (if it
    /// can tell).
    pub async fn heartbeat(
        &self,
        server: &ServerId,
        agent_version: &str,
        memory_mb: Option<u64>,
    ) -> Result<(), ServerStoreError> {
        self.store.seen(server, agent_version, memory_mb, self.clock.now()).await
    }

    /// Sets what `server` takes (`prod`, `preview`, `build`, comma or space separated): placement puts
    /// production apps only on `prod` servers and previews only on `preview` ones (decision 0024).
    pub async fn label(&self, server: &str, labels: &str) -> Result<(), LabelServerError> {
        let labels = ServerLabel::parse_set(labels)?;
        let id = ServerId::parse(server).map_err(|_| LabelServerError::NoSuchServer(server.to_owned()))?;
        if self.store.label(&id, labels).await? {
            Ok(())
        } else {
            Err(LabelServerError::NoSuchServer(server.to_owned()))
        }
    }

    /// Every server with whether it is online now.
    pub async fn list(&self) -> Result<Vec<(ServerRecord, Connection)>, ServerStoreError> {
        let now = self.clock.now();
        Ok(self
            .store
            .list()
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
        let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
        let servers = Servers { store: &store, clock: &clock };
        block_on(servers.heartbeat(&ServerId::parse("srv_1").unwrap(), "0.1.0", None)).unwrap();
        assert_eq!(block_on(servers.list()).unwrap()[0].1, Connection::Online);
        clock.advance(Duration::from_secs(61));
        assert_eq!(block_on(servers.list()).unwrap()[0].1, Connection::Offline);
    }

    #[test]
    fn labels_a_server_that_called_in_with_what_placement_reads() {
        let (store, clock) = (MemoryServers::default(), ManualClock::at(0));
        let servers = Servers { store: &store, clock: &clock };
        block_on(servers.heartbeat(&ServerId::parse("srv_1").unwrap(), "0.1.0", None)).unwrap();
        block_on(servers.label("srv_1", "prod build")).unwrap();
        assert_eq!(block_on(servers.list()).unwrap()[0].0.labels.len(), 2);
        let unknown = block_on(servers.label("srv_1", "gpu"));
        assert_eq!(unknown, Err(LabelServerError::Label(LabelError("gpu".to_owned()))));
        let missing = block_on(servers.label("srv_9", "prod"));
        assert_eq!(missing, Err(LabelServerError::NoSuchServer("srv_9".to_owned())));
    }
}
