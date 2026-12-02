use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use weft_domain::ProjectId;
use weft_ports::{KEPT_LOG_LINES, LogLine, LogStore, LogStoreError, NewLogLine};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryLogs {
    data: Mutex<(u64, BTreeMap<ProjectId, VecDeque<LogLine>>)>,
}

impl LogStore for MemoryLogs {
    async fn append(&self, project: &ProjectId, lines: Vec<NewLogLine>) -> Result<(), LogStoreError> {
        let mut data = lock(&self.data);
        let (next, projects) = &mut *data;
        let kept = projects.entry(project.clone()).or_default();
        for line in lines {
            *next += 1;
            kept.push_back(LogLine {
                seq: *next,
                revision: line.revision,
                process: line.process,
                at: line.at,
                text: line.text,
            });
        }
        while kept.len() > KEPT_LOG_LINES {
            kept.pop_front();
        }
        Ok(())
    }

    async fn tail(&self, project: &ProjectId, limit: usize) -> Result<Vec<LogLine>, LogStoreError> {
        let data = lock(&self.data);
        let kept = data.1.get(project).map(|k| k.iter().cloned().collect::<Vec<_>>()).unwrap_or_default();
        Ok(kept.get(kept.len().saturating_sub(limit)..).unwrap_or_default().to_vec())
    }

    async fn after(
        &self,
        project: &ProjectId,
        seq: u64,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogStoreError> {
        let data = lock(&self.data);
        let kept = data.1.get(project);
        Ok(kept.map(|k| k.iter().filter(|l| l.seq > seq).take(limit).cloned().collect()).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::log_store_contract!((MemoryLogs::default(), ()));
}
