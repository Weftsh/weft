//! Reports of abuse and takedowns (decision 0089, `specs/tla/Takedown.tla`), and what Google's Web Risk lists.

use std::future::Future;

use weft_domain::abuse::{NewReport, Report, Takedown};
use weft_domain::reputation::Threat;
use weft_domain::{ProjectId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AbuseStoreError {
    #[error("reports and takedowns are unavailable: {0}")]
    Unavailable(String),
}

/// Reports of abuse, and the projects taken down.
///
/// - `report` keeps a report made at `at` under `id`, or, while the same project has an open report for the same
///   reason, counts that one again (one more time, made last at `at`) and keeps what this one said with it
///   (`Report::keep`); either way, the report as it now stands.
/// - `open_reports`: every open report, the most recently made first.
/// - `dismiss` closes an open report with nothing done; false when no open report has that id.
/// - `take_down` is the operator's: the project is down from now, however it stood, and its open reports close as
///   taken down.
/// - `take_down_unless_cleared` is the reputation check's: one write, made only while the project is up and the
///   operator has not restored it (`Takedown.tla`'s `OperatorHasTheLastWord`), which closes its open reports as
///   `take_down` does; true when it took the project down.
/// - `restore` puts a project back, and from then the check leaves it alone; false when it was not down.
/// - `taken_down`: every project down now, the most recent first; `takedown_of`: one project's.
pub trait AbuseStore: Send + Sync {
    fn report(
        &self,
        report: NewReport,
        id: &str,
        at: Timestamp,
    ) -> impl Future<Output = Result<Report, AbuseStoreError>> + Send;

    fn open_reports(&self) -> impl Future<Output = Result<Vec<Report>, AbuseStoreError>> + Send;

    fn dismiss(&self, id: &str) -> impl Future<Output = Result<bool, AbuseStoreError>> + Send;

    fn take_down(&self, takedown: &Takedown) -> impl Future<Output = Result<(), AbuseStoreError>> + Send;

    fn take_down_unless_cleared(
        &self,
        takedown: &Takedown,
    ) -> impl Future<Output = Result<bool, AbuseStoreError>> + Send;

    fn restore(&self, project: &ProjectId) -> impl Future<Output = Result<bool, AbuseStoreError>> + Send;

    fn taken_down(&self) -> impl Future<Output = Result<Vec<Takedown>, AbuseStoreError>> + Send;

    fn takedown_of(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Takedown>, AbuseStoreError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReputationError {
    /// The service would not answer: the operator's key refused, or the question not taken.
    #[error("Web Risk refused: {0}")]
    Refused(String),
    #[error("Web Risk could not be reached: {0}")]
    Unavailable(String),
}

/// Whether an address is listed as a threat (Google's Web Risk, decision 0089).
pub trait UrlReputation: Send + Sync {
    /// What `url` is listed for: nothing when it is not listed.
    fn listed(&self, url: &str) -> impl Future<Output = Result<Vec<Threat>, ReputationError>> + Send;
}
