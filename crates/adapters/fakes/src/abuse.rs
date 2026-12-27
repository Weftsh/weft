//! Reports of abuse and takedowns in memory, one lock around each change; and a Web Risk that lists what a test
//! says.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::abuse::{NewReport, Report, ReportState, Said, Takedown};
use weft_domain::reputation::Threat;
use weft_domain::{ProjectId, ProjectSlug, Timestamp, without_nul};
use weft_ports::{AbuseStore, AbuseStoreError, ReputationError, TellsOfTakedowns, UrlReputation, Word};

use crate::{MemoryActivity, lock};

#[derive(Debug, Clone)]
struct Standing {
    takedown: Takedown,
    down: bool,
    cleared: bool,
}

#[derive(Debug, Default)]
struct Held {
    reports: Vec<Report>,
    standings: BTreeMap<ProjectId, Standing>,
    /// Put back once the takedowns of some projects are next read (`put_back_once_read`).
    back: Option<ProjectId>,
}

impl MemoryAbuse {
    /// How often every takedown was read at once, which no call a server makes every few seconds may do (decision
    /// 0162).
    pub fn whole_reads(&self) -> usize {
        self.1.so_far()
    }

    /// `project` is put back right after the takedowns of some projects are next read (`taken_down_of`): what an
    /// operator does between two reads.
    pub fn put_back_once_read(&self, project: &ProjectId) {
        lock(&self.0).back = Some(project.clone());
    }
}

impl Held {
    /// The takedowns that stand of the projects `asked` takes, the most recent first.
    fn down(&self, asked: impl Fn(&ProjectId) -> bool) -> Vec<Takedown> {
        let standing = self.standings.values().filter(|s| s.down && asked(&s.takedown.project));
        let mut down: Vec<Takedown> = standing.map(|s| s.takedown.clone()).collect();
        down.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.project.cmp(&b.project)));
        down
    }

    fn close_reports_of(&mut self, project: &ProjectId) {
        for report in &mut self.reports {
            if report.project == *project && report.state == ReportState::Open {
                report.state = ReportState::TakenDown;
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct MemoryAbuse(Mutex<Held>, crate::reads::Reads);

impl AbuseStore for MemoryAbuse {
    async fn report(&self, report: NewReport, id: &str, at: Timestamp) -> Result<Report, AbuseStoreError> {
        let mut held = lock(&self.0);
        let open = held.reports.iter_mut().find(|r| {
            r.state == ReportState::Open && r.project == report.project && r.reason == report.reason
        });
        if let Some(open) = open {
            open.times = open.times.saturating_add(1);
            open.last_at = at;
            let NewReport { address, details, contact, .. } = report;
            open.keep(Said { url: address.url, details, contact, at });
            return Ok(open.clone());
        }
        let NewReport { address, project, team, reason, details, contact, by } = report;
        let kept = Report {
            id: id.to_owned(),
            address,
            project,
            team,
            reason,
            details: without_nul(details),
            contact: contact.map(without_nul),
            by,
            times: 1,
            first_at: at,
            last_at: at,
            state: ReportState::Open,
            later: Vec::new(),
            deleted_as: None,
        };
        held.reports.push(kept.clone());
        Ok(kept)
    }

    async fn open_reports(&self) -> Result<Vec<Report>, AbuseStoreError> {
        let mut open: Vec<Report> =
            lock(&self.0).reports.iter().filter(|r| r.state == ReportState::Open).cloned().collect();
        open.sort_by(|a, b| b.last_at.cmp(&a.last_at).then_with(|| b.id.cmp(&a.id)));
        Ok(open)
    }

    async fn dismiss(&self, id: &str) -> Result<bool, AbuseStoreError> {
        let mut held = lock(&self.0);
        let open = held.reports.iter_mut().find(|r| r.id == id && r.state == ReportState::Open);
        Ok(open.map(|report| report.state = ReportState::Dismissed).is_some())
    }

    async fn take_down(&self, takedown: &Takedown) -> Result<(), AbuseStoreError> {
        let mut held = lock(&self.0);
        held.close_reports_of(&takedown.project);
        let standing = Standing { takedown: takedown.clone(), down: true, cleared: false };
        held.standings.insert(takedown.project.clone(), standing);
        Ok(())
    }

    async fn taken_down(&self) -> Result<Vec<Takedown>, AbuseStoreError> {
        self.1.one_more();
        Ok(lock(&self.0).down(|_| true))
    }

    async fn taken_down_of(&self, projects: &[ProjectId]) -> Result<Vec<Takedown>, AbuseStoreError> {
        let mut held = lock(&self.0);
        let down = held.down(|project| projects.contains(project));
        if let Some(back) = held.back.take()
            && let Some(standing) = held.standings.get_mut(&back)
        {
            standing.down = false;
        }
        Ok(down)
    }

    async fn takedown_of(&self, project: &ProjectId) -> Result<Option<Takedown>, AbuseStoreError> {
        Ok(lock(&self.0).standings.get(project).filter(|s| s.down).map(|s| s.takedown.clone()))
    }
}

impl TellsOfTakedowns<MemoryActivity> for MemoryAbuse {
    async fn take_down_unless_cleared(
        &self,
        activity: &MemoryActivity,
        takedown: &Takedown,
        word: &Word,
    ) -> Result<bool, AbuseStoreError> {
        let mut held = lock(&self.0);
        if held.standings.get(&takedown.project).is_some_and(|s| s.down || s.cleared) {
            return Ok(false);
        }
        activity.say(word).map_err(AbuseStoreError::Unavailable)?;
        held.close_reports_of(&takedown.project);
        let standing = Standing { takedown: takedown.clone(), down: true, cleared: false };
        held.standings.insert(takedown.project.clone(), standing);
        Ok(true)
    }

    async fn restore(
        &self,
        activity: &MemoryActivity,
        project: &ProjectId,
        word: &Word,
    ) -> Result<bool, AbuseStoreError> {
        let mut held = lock(&self.0);
        let Some(standing) = held.standings.get_mut(project).filter(|s| s.down) else { return Ok(false) };
        activity.say(word).map_err(AbuseStoreError::Unavailable)?;
        standing.down = false;
        standing.cleared = true;
        Ok(true)
    }
}

/// A Web Risk in memory: an address is listed for what a test lists it for, and nothing else. It keeps every
/// address asked about, and can be made to refuse, as a key Google does not know is.
#[derive(Debug, Default)]
pub struct FakeReputation {
    listings: Mutex<BTreeMap<String, Vec<Threat>>>,
    asked: Mutex<Vec<String>>,
    refusing: Mutex<bool>,
}

impl FakeReputation {
    /// From now on, `url` is listed for `threats`; for nothing when they are empty.
    pub fn list(&self, url: &str, threats: &[Threat]) {
        lock(&self.listings).insert(url.to_owned(), threats.to_vec());
    }

    /// From now on, every question is refused, or none is.
    pub fn refuse(&self, refusing: bool) {
        *lock(&self.refusing) = refusing;
    }

    /// Every address asked about, in order.
    pub fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

impl UrlReputation for FakeReputation {
    async fn listed(&self, url: &str) -> Result<Vec<Threat>, ReputationError> {
        lock(&self.asked).push(url.to_owned());
        if *lock(&self.refusing) {
            return Err(ReputationError::Refused("API key not valid".to_owned()));
        }
        Ok(lock(&self.listings).get(url).cloned().unwrap_or_default())
    }
}

impl MemoryAbuse {
    /// Keeps the project's name with the reports of it as it is deleted (decision 0193), and forgets the rest: the
    /// reports are the operator's, not the team's to delete.
    pub fn project_deleted(&self, project: &ProjectId, name: &ProjectSlug) {
        let mut held = lock(&self.0);
        for report in held.reports.iter_mut().filter(|report| &report.project == project) {
            report.deleted_as = Some(name.clone());
        }
        held.standings.remove(project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::abuse_store_contract!((MemoryAbuse::default(), ()));
    weft_testkit::tells_of_takedowns_contract!(((MemoryAbuse::default(), MemoryActivity::default()), ()));

    fn canned() -> (FakeReputation, ()) {
        let reputation = FakeReputation::default();
        for (url, threats) in weft_testkit::url_reputation::CANNED_LISTINGS {
            reputation.list(url, threats);
        }
        (reputation, ())
    }

    weft_testkit::url_reputation_contract!(canned());
}
