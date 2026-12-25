//! The passes over the teams' buckets, in memory (decision 0258), under the deployments' one lock.

use weft_domain::{ProjectId, Revision, Timestamp};
use weft_ports::{BucketPasses, DeploymentStoreError, Uncleared};

use crate::{MemoryDeployments, lock};

impl BucketPasses for MemoryDeployments {
    async fn uncleared(
        &self,
        projects: &[ProjectId],
        first_by: Timestamp,
        most: usize,
    ) -> Result<Vec<Uncleared>, DeploymentStoreError> {
        let data = lock(&self.0);
        let waits = |revision: &Revision| {
            let alias = data.aliases.get(&revision.project).cloned().unwrap_or_default();
            let passed = data.passes.get(&revision.id);
            let due = passed.is_none_or(|(first, last)| !last && *first <= first_by);
            (due && revision.gone(&alias)).then(|| Uncleared {
                project: revision.project.clone(),
                revision: revision.id.clone(),
                first: passed.map(|(first, _)| *first),
            })
        };
        let all = projects.iter().filter_map(|project| data.revisions.get(project)).flatten();
        Ok(all.filter_map(waits).take(most).collect())
    }

    async fn note_pass(&self, of: &Uncleared, now: Timestamp) -> Result<(), DeploymentStoreError> {
        let mut data = lock(&self.0);
        match (data.passes.get_mut(&of.revision), of.first) {
            (None, None) => drop(data.passes.insert(of.revision.clone(), (now, false))),
            (Some((first, last)), Some(read)) if *first == read => *last = true,
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::bucket_passes_contract!((MemoryDeployments::default(), ()));
}
