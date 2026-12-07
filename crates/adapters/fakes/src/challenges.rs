//! The values of DNS-01 challenges servers asked for, kept beside the servers in `MemoryServers` (decision 0101).

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ServerId, Timestamp};
use weft_ports::{ChallengeStore, ServerStoreError, StoredChallenge};

use crate::lock;
use crate::servers::MemoryServers;

/// Each challenge's lease, by (name, value, server), the order they are listed in.
#[derive(Debug, Default)]
pub(crate) struct Held(Mutex<BTreeMap<(String, String, ServerId), Timestamp>>);

impl ChallengeStore for MemoryServers {
    async fn store_challenge(
        &self,
        challenge: StoredChallenge,
        now: Timestamp,
    ) -> Result<(), ServerStoreError> {
        let mut held = lock(&self.5.0);
        held.retain(|_, until| *until > now);
        held.insert((challenge.name, challenge.value, challenge.server), challenge.until);
        Ok(())
    }

    async fn drop_challenge(
        &self,
        server: &ServerId,
        name: &str,
        value: &str,
    ) -> Result<(), ServerStoreError> {
        lock(&self.5.0).remove(&(name.to_owned(), value.to_owned(), server.clone()));
        Ok(())
    }

    async fn live_challenges(&self, now: Timestamp) -> Result<Vec<StoredChallenge>, ServerStoreError> {
        let held = lock(&self.5.0);
        Ok(held
            .iter()
            .filter(|(_, until)| **until > now)
            .map(|((name, value, server), until)| StoredChallenge {
                server: server.clone(),
                name: name.clone(),
                value: value.clone(),
                until: *until,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::challenge_store_contract!((MemoryServers::default(), ()));
}
