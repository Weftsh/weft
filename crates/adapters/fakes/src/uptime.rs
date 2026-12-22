use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{Check, KEPT_OUTAGES, KEPT_UPTIME_CHECKS, Outage, ProjectId, UptimeChange, UptimeStanding};
use weft_ports::{Recorded, TellsOfUptime, UptimeRecord, UptimeStore, UptimeStoreError, Word};

use crate::{MemoryActivity, lock};

#[derive(Debug, Default)]
struct Kept {
    claimed: BTreeSet<u64>,
    /// By minute, the first recorded for each.
    checks: BTreeMap<u64, Check>,
    standing: Option<UptimeStanding>,
    outages: Vec<Outage>,
}

#[derive(Debug, Default)]
pub struct MemoryUptime {
    projects: Mutex<BTreeMap<ProjectId, Kept>>,
}

impl UptimeStore for MemoryUptime {
    async fn claim(&self, project: &ProjectId, minute: u64) -> Result<bool, UptimeStoreError> {
        Ok(lock(&self.projects).entry(project.clone()).or_default().claimed.insert(minute))
    }

    async fn read(&self, project: &ProjectId, since: u64) -> Result<UptimeRecord, UptimeStoreError> {
        let projects = lock(&self.projects);
        let Some(kept) = projects.get(project) else { return Ok(UptimeRecord::default()) };
        Ok(UptimeRecord {
            standing: kept.standing.clone(),
            checks: kept.checks.range(since..).map(|(_, check)| check.clone()).collect(),
            outages: kept.outages.clone(),
        })
    }
}

impl TellsOfUptime<MemoryActivity> for MemoryUptime {
    async fn record(
        &self,
        activity: &MemoryActivity,
        project: &ProjectId,
        check: &Check,
        told: Option<&(UptimeChange, Word)>,
    ) -> Result<Recorded, UptimeStoreError> {
        let mut projects = lock(&self.projects);
        let kept = projects.entry(project.clone()).or_default();
        let mut change = None;
        if let Some(applied) = UptimeStanding::apply(kept.standing.as_ref(), check) {
            if let Some(made) = &applied.change {
                let Some((_, word)) = told.filter(|(of, _)| of == made) else {
                    let ever_healthy = applied.standing.ever_healthy;
                    return Ok(Recorded::Untold { change: made.clone(), ever_healthy });
                };
                activity.say(word).map_err(UptimeStoreError::Unavailable)?;
            }
            kept.standing = Some(applied.standing);
            change = applied.change;
        }
        match &change {
            Some(UptimeChange::Down { since, reason, .. }) => {
                kept.outages.push(Outage { started: *since, ended: None, reason: reason.clone() });
            }
            Some(UptimeChange::Up { at, .. }) => {
                if let Some(open) = kept.outages.iter_mut().find(|outage| outage.ended.is_none()) {
                    open.ended = Some(*at);
                }
            }
            None => {}
        }
        let oldest = check.at.minus(KEPT_UPTIME_CHECKS).as_millis();
        let long_over = check.at.minus(KEPT_OUTAGES);
        kept.checks.entry(check.minute).or_insert_with(|| check.clone());
        kept.checks.retain(|minute, _| *minute >= oldest);
        kept.claimed.retain(|minute| *minute >= oldest);
        kept.outages.retain(|outage| outage.ended.is_none_or(|ended| ended >= long_over));
        Ok(Recorded::Kept(change))
    }
}

impl MemoryUptime {
    /// Forgets the project's uptime checks, standing and outages, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.projects).remove(project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::uptime_store_contract!(((MemoryUptime::default(), MemoryActivity::default()), ()));
}
