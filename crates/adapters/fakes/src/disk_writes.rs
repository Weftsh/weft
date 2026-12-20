use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{DiskWrites, ProjectId};
use weft_ports::{DiskWriteStore, DiskWriteStoreError};

use crate::lock;

/// Each project's measures by revision and server, with when each was sent.
type Measures = BTreeMap<(String, String), (DiskWrites, u64)>;

#[derive(Debug, Default)]
pub struct MemoryDiskWrites {
    projects: Mutex<BTreeMap<ProjectId, Measures>>,
}

impl DiskWriteStore for MemoryDiskWrites {
    async fn record(
        &self,
        project: &ProjectId,
        server: &str,
        measured: Vec<(String, DiskWrites)>,
        at: u64,
    ) -> Result<(), DiskWriteStoreError> {
        let mut projects = lock(&self.projects);
        let kept = projects.entry(project.clone()).or_default();
        for (revision, writes) in measured {
            let key = (revision, server.to_owned());
            if writes.is_empty() {
                kept.remove(&key);
            } else {
                kept.insert(key, (writes, at));
            }
        }
        Ok(())
    }

    async fn read(
        &self,
        project: &ProjectId,
        since: u64,
    ) -> Result<BTreeMap<String, DiskWrites>, DiskWriteStoreError> {
        let projects = lock(&self.projects);
        let mut read: BTreeMap<String, DiskWrites> = BTreeMap::new();
        for ((revision, _), (writes, at)) in projects.get(project).into_iter().flatten() {
            if *at >= since {
                let merged = read.remove(revision).unwrap_or_default().merged(writes.clone());
                read.insert(revision.clone(), merged);
            }
        }
        Ok(read)
    }
}

impl MemoryDiskWrites {
    /// Forgets what the project's apps wrote to disks, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.projects).remove(project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::disk_write_store_contract!((MemoryDiskWrites::default(), ()));
}
