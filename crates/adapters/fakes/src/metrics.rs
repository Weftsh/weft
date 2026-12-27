use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{ProjectId, Timestamp};
use weft_ports::{MetricRow, MetricStore, MetricStoreError, kept_metric_minutes};

use crate::lock;
use crate::reads::Reads;

/// Each project's rows by minute, revision and server, the order `read` returns them in.
type Rows = BTreeMap<(u64, String, String), MetricRow>;

#[derive(Debug, Default)]
pub struct MemoryMetrics {
    projects: Mutex<BTreeMap<ProjectId, Rows>>,
    reads: Reads,
}

impl MetricStore for MemoryMetrics {
    async fn record_projects(
        &self,
        rows: Vec<(ProjectId, MetricRow)>,
        now: Timestamp,
    ) -> Result<(), MetricStoreError> {
        let named: BTreeSet<ProjectId> = rows.iter().map(|(project, _)| project.clone()).collect();
        let mut projects = lock(&self.projects);
        for (project, row) in rows {
            let key = (row.minute, row.revision.clone(), row.server.clone());
            projects.entry(project).or_default().insert(key, row);
        }
        let window = kept_metric_minutes(now);
        for (_, kept) in projects.iter_mut().filter(|(project, _)| named.contains(project)) {
            kept.retain(|(minute, ..), _| window.contains(minute));
        }
        Ok(())
    }

    async fn read(
        &self,
        project: &ProjectId,
        revision: Option<&str>,
        since: u64,
    ) -> Result<Vec<MetricRow>, MetricStoreError> {
        self.reads.one_more();
        let projects = lock(&self.projects);
        let rows = projects.get(project).into_iter().flat_map(|kept| kept.values());
        let wanted = rows.filter(|row| row.minute >= since && revision.is_none_or(|r| row.revision == r));
        Ok(wanted.cloned().collect())
    }

    async fn read_projects(
        &self,
        projects: &[ProjectId],
        since: u64,
    ) -> Result<Vec<(ProjectId, MetricRow)>, MetricStoreError> {
        self.reads.one_more();
        let kept = lock(&self.projects);
        let wanted = kept.iter().filter(|(project, _)| projects.contains(project));
        let rows = wanted.flat_map(|(project, rows)| rows.values().map(move |row| (project, row)));
        Ok(rows.filter(|(_, row)| row.minute >= since).map(|(p, row)| (p.clone(), row.clone())).collect())
    }
}

impl MemoryMetrics {
    /// How often minutes were read, of one project or of many.
    pub fn reads(&self) -> usize {
        self.reads.so_far()
    }

    /// Forgets the project's minutes, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.projects).remove(project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::metric_store_contract!((MemoryMetrics::default(), ()));
}
