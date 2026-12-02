//! The activity log, in memory.

use std::sync::Mutex;

use weft_domain::{Activity, TeamId};
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryActivity(Mutex<Vec<Activity>>);

impl ActivityStore for MemoryActivity {
    async fn record(&self, entry: Activity) -> Result<(), ActivityStoreError> {
        lock(&self.0).push(entry);
        Ok(())
    }

    async fn recent(&self, team: &TeamId, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(lock(&self.0).iter().rev().filter(|e| &e.team == team).take(limit).cloned().collect())
    }

    async fn recent_by(
        &self,
        team: &TeamId,
        by: &str,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let log = lock(&self.0);
        Ok(log.iter().rev().filter(|e| &e.team == team && e.by == by).take(limit).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::activity_store_contract!((MemoryActivity::default(), ()));
}
