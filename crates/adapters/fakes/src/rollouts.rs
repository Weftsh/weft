//! The agent rollout kept in memory, with a revision every save moves on.

use std::sync::Mutex;

use weft_domain::Rollout;
use weft_ports::{RolloutStore, RolloutStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryRollouts(Mutex<Option<(Rollout, u64)>>);

impl RolloutStore for MemoryRollouts {
    async fn current(&self) -> Result<Option<(Rollout, u64)>, RolloutStoreError> {
        Ok(lock(&self.0).clone())
    }

    async fn save(&self, rollout: &Rollout, revision: Option<u64>) -> Result<Option<u64>, RolloutStoreError> {
        let mut kept = lock(&self.0);
        if kept.as_ref().map(|(_, at)| *at) != revision {
            return Ok(None);
        }
        let next = revision.map_or(1, |at| at + 1);
        *kept = Some((rollout.clone(), next));
        Ok(Some(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::rollout_store_contract!((MemoryRollouts::default(), ()));
}
