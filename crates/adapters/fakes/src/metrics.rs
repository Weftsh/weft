use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::ProjectId;
use weft_ports::{KEPT_METRIC_MINUTES, MINUTE_MS, MetricRow, MetricStore, MetricStoreError};

use crate::lock;

/// Each project's rows by minute, revision and server, the order `read` returns them in.
type Rows = BTreeMap<(u64, String, String), MetricRow>;

#[derive(Debug, Default)]
pub struct MemoryMetrics {
    projects: Mutex<BTreeMap<ProjectId, Rows>>,
}

impl MetricStore for MemoryMetrics {
    async fn record(&self, project: &ProjectId, rows: Vec<MetricRow>) -> Result<(), MetricStoreError> {
        let mut projects = lock(&self.projects);
        let kept = projects.entry(project.clone()).or_default();
        for row in rows {
            kept.insert((row.minute, row.revision.clone(), row.server.clone()), row);
        }
        if let Some(newest) = kept.keys().next_back().map(|(minute, ..)| *minute) {
            let oldest = newest.saturating_sub(KEPT_METRIC_MINUTES * MINUTE_MS);
            kept.retain(|(minute, ..), _| *minute >= oldest);
        }
        Ok(())
    }

    async fn read(
        &self,
        project: &ProjectId,
        revision: Option<&str>,
        since: u64,
    ) -> Result<Vec<MetricRow>, MetricStoreError> {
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
        let kept = lock(&self.projects);
        let wanted = kept.iter().filter(|(project, _)| projects.contains(project));
        let rows = wanted.flat_map(|(project, rows)| rows.values().map(move |row| (project, row)));
        Ok(rows.filter(|(_, row)| row.minute >= since).map(|(p, row)| (p.clone(), row.clone())).collect())
    }
}

impl MemoryMetrics {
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
