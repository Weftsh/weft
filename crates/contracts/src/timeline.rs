//! A live multi-step run timeline on the wire (decision 0194).

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use weft_domain::{
    RetryBranch, RunKind, RunTimeline, StepState, TimelineStep, deploy_timeline, elapsed_words,
    provision_timeline,
};

/// A run's timeline as the API answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TimelineView {
    /// `deploy` or `provision`.
    pub kind: String,
    pub title: String,
    pub steps: Vec<TimelineStepView>,
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
    /// Elapsed words while running, or frozen once `finished_at` is known: `"14s"`, `"1m 05s"`,
    /// `"2h 03m"`. Omitted when a terminal run has no stored completion time (rather than inventing one).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[schema(required = false)]
    pub elapsed: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chips: Vec<String>,
    /// 0-based index of the active step, or the last completed/failed one.
    pub current_index: usize,
}

/// One step on a timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TimelineStepView {
    pub id: String,
    pub name: String,
    /// `pending`, `active`, `complete`, or `failed`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_status: Option<String>,
    /// For the ↻ N pill after a self-heal; omitted when zero.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retry_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<RetryBranchView>,
}

/// An active retry branch on a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RetryBranchView {
    pub reason: String,
    pub attempt: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl TimelineView {
    pub fn of(timeline: &RunTimeline, now: weft_domain::Timestamp) -> Self {
        let end = timeline.finished_at.unwrap_or(now);
        Self {
            kind: match timeline.kind {
                RunKind::Deploy => "deploy",
                RunKind::Provision => "provision",
            }
            .to_owned(),
            title: timeline.title.clone(),
            steps: timeline.steps.iter().map(TimelineStepView::of).collect(),
            started_at: timeline.started_at.as_millis(),
            finished_at: timeline.finished_at.map(weft_domain::Timestamp::as_millis),
            elapsed: elapsed_words(timeline.started_at, end),
            chips: timeline.chips.clone(),
            current_index: timeline.current_index,
        }
    }

    /// A coarse deploy timeline from status and an optional wait reason.
    #[allow(clippy::too_many_arguments)] // status flags and times stay named for the view builders
    pub fn deploy(
        title: impl Into<String>,
        chips: Vec<String>,
        building: bool,
        failed: bool,
        finished_ok: bool,
        waits: Option<&str>,
        started_at: weft_domain::Timestamp,
        now: weft_domain::Timestamp,
    ) -> Self {
        Self::of(
            &deploy_timeline(title.into(), chips, building, failed, finished_ok, waits, started_at, now),
            now,
        )
    }

    /// A provision timeline from the server's standing.
    pub fn provision(
        title: impl Into<String>,
        chips: Vec<String>,
        server_status: &str,
        has_address: bool,
        edge_pending: bool,
        started_at: weft_domain::Timestamp,
        now: weft_domain::Timestamp,
    ) -> Self {
        Self::of(
            &provision_timeline(
                title.into(),
                chips,
                server_status,
                has_address,
                edge_pending,
                started_at,
                now,
                &[],
            ),
            now,
        )
    }
}

impl TimelineStepView {
    fn of(step: &TimelineStep) -> Self {
        Self {
            id: step.id.clone(),
            name: step.name.clone(),
            state: match step.state {
                StepState::Pending => "pending",
                StepState::Active => "active",
                StepState::Complete => "complete",
                StepState::Failed => "failed",
            }
            .to_owned(),
            sub_status: step.sub_status.clone(),
            retry_count: step.retry_count,
            retry: step.retry.as_ref().map(RetryBranchView::of),
        }
    }
}

impl RetryBranchView {
    fn of(branch: &RetryBranch) -> Self {
        Self { reason: branch.reason.clone(), attempt: branch.attempt }
    }
}
