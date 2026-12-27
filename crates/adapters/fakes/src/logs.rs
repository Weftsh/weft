use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;

use weft_domain::{ProjectId, without_nul};
use weft_ports::{
    BUILD_PROCESS, KEPT_BUILD_LINES, KEPT_BUILDS, KEPT_LOG_LINES, LogLine, LogStore, LogStoreError,
    NewLogLine,
};

use crate::lock;

/// Each project's stream, and its builds' logs, the one written to last at the end.
#[derive(Debug, Default)]
struct Kept {
    next: u64,
    streams: BTreeMap<ProjectId, VecDeque<LogLine>>,
    builds: BTreeMap<ProjectId, Vec<(String, VecDeque<LogLine>)>>,
}

#[derive(Debug, Default)]
pub struct MemoryLogs {
    data: Mutex<Kept>,
}

impl Kept {
    fn keep_build_line(&mut self, project: &ProjectId, line: &LogLine) {
        let builds = self.builds.entry(project.clone()).or_default();
        let at = builds.iter().position(|(revision, _)| *revision == line.revision);
        let mut build = at.map_or_else(|| (line.revision.clone(), VecDeque::new()), |at| builds.remove(at));
        build.1.push_back(line.clone());
        while build.1.len() > KEPT_BUILD_LINES {
            build.1.pop_front();
        }
        builds.push(build);
        let beyond = builds.len().saturating_sub(KEPT_BUILDS);
        builds.drain(..beyond);
    }
}

impl LogStore for MemoryLogs {
    async fn append_projects(&self, lines: Vec<(ProjectId, NewLogLine)>) -> Result<(), LogStoreError> {
        let named: BTreeSet<ProjectId> = lines.iter().map(|(project, _)| project.clone()).collect();
        let mut data = lock(&self.data);
        for (project, line) in lines {
            data.next += 1;
            let line = LogLine {
                seq: data.next,
                revision: line.revision,
                process: line.process,
                at: line.at,
                text: without_nul(line.text),
            };
            if line.process == BUILD_PROCESS {
                data.keep_build_line(&project, &line);
            }
            data.streams.entry(project).or_default().push_back(line);
        }
        for (_, kept) in data.streams.iter_mut().filter(|(project, _)| named.contains(project)) {
            kept.drain(..kept.len().saturating_sub(KEPT_LOG_LINES));
        }
        Ok(())
    }

    async fn tail(&self, project: &ProjectId, limit: usize) -> Result<Vec<LogLine>, LogStoreError> {
        let data = lock(&self.data);
        let kept =
            data.streams.get(project).map(|k| k.iter().cloned().collect::<Vec<_>>()).unwrap_or_default();
        Ok(kept.get(kept.len().saturating_sub(limit)..).unwrap_or_default().to_vec())
    }

    async fn after(
        &self,
        project: &ProjectId,
        seq: u64,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogStoreError> {
        let data = lock(&self.data);
        let kept = data.streams.get(project);
        Ok(kept.map(|k| k.iter().filter(|l| l.seq > seq).take(limit).cloned().collect()).unwrap_or_default())
    }

    async fn build_log(
        &self,
        project: &ProjectId,
        revision: &str,
        after: u64,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogStoreError> {
        let data = lock(&self.data);
        let builds = data.builds.get(project).into_iter().flatten();
        let build = builds.filter(|(kept, _)| kept == revision).flat_map(|(_, lines)| lines);
        Ok(build.filter(|l| l.seq > after).take(limit).cloned().collect())
    }
}

impl MemoryLogs {
    /// Forgets the project's logs and its builds' logs, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        let mut data = lock(&self.data);
        data.streams.remove(project);
        data.builds.remove(project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::log_store_contract!((MemoryLogs::default(), ()));
}
