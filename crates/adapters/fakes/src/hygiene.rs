use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ServerHygiene, ServerId, TeamId, Timestamp};
use weft_ports::{HygieneStore, HygieneStoreError};

use crate::lock;

/// Each server's last Server Hygiene & Patch Status report, with its team and since when it has needed attention.
#[derive(Debug, Default)]
pub struct MemoryHygiene {
    servers: Mutex<BTreeMap<ServerId, Kept>>,
}

#[derive(Debug)]
struct Kept {
    team: TeamId,
    said: ServerHygiene,
    attention_since: Option<Timestamp>,
}

impl HygieneStore for MemoryHygiene {
    async fn record(
        &self,
        team: &TeamId,
        said: ServerHygiene,
    ) -> Result<Option<Timestamp>, HygieneStoreError> {
        let mut servers = lock(&self.servers);
        let kept = servers.get(&said.server);
        if kept.is_some_and(|kept| &kept.team != team || kept.said.at > said.at) {
            return Ok(None);
        }
        let since = said.attention_since(kept.and_then(|kept| kept.attention_since));
        servers.insert(said.server.clone(), Kept { team: team.clone(), said, attention_since: since });
        Ok(since)
    }

    async fn read(&self, team: &TeamId, since: Timestamp) -> Result<Vec<ServerHygiene>, HygieneStoreError> {
        let servers = lock(&self.servers);
        Ok(servers
            .values()
            .filter(|kept| &kept.team == team && kept.said.at >= since)
            .map(|kept| kept.said.clone())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::hygiene_store_contract!((MemoryHygiene::default(), ()));
}
