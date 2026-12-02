//! The activity log, in memory.

use std::sync::Mutex;

use weft_domain::Activity;
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryActivity(Mutex<Vec<Activity>>);

impl ActivityStore for MemoryActivity {
    async fn record(&self, entry: Activity) -> Result<(), ActivityStoreError> {
        lock(&self.0).push(entry);
        Ok(())
    }

    async fn recent(&self, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(lock(&self.0).iter().rev().take(limit).cloned().collect())
    }

    async fn recent_by(&self, by: &str, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(lock(&self.0).iter().rev().filter(|e| e.by == by).take(limit).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::activity_store_contract!((MemoryActivity::default(), ()));
}
