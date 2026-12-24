//! Building a timeline from events and from coarse server/deploy status.

use super::{ProgressEvent, RetryBranch, RunKind, RunTimeline, StepState, TimelineStep, timeline_of};
use crate::time::Timestamp;

/// A provision timeline from the server's standing, with optional progress events for finer detail.
///
/// - `provisioning` with no address → create active
/// - `provisioning` with address, or `not installed` → install active (create complete)
/// - `online` / `active` → all complete, or edge active when `edge_pending`
/// - `offline` while not yet ready → failed on the active step
///
/// A server a person connected (`not installed`) has no create step: Weft did not make it.
#[allow(clippy::too_many_arguments)] // standing inputs are one argument each; a struct would only rename them
pub fn provision_timeline(
    title: String,
    chips: Vec<String>,
    server_status: &str,
    has_address: bool,
    edge_pending: bool,
    started_at: Timestamp,
    now: Timestamp,
    events: &[ProgressEvent],
) -> RunTimeline {
    let status = server_status.trim().to_ascii_lowercase();
    let mut timeline =
        cloud_timeline(title, chips, &status, has_address, edge_pending, started_at, now, events);
    if status == "not installed" {
        timeline.steps.retain(|step| step.id != "create");
        timeline.current_index = timeline.current_index.saturating_sub(1);
    }
    timeline
}

/// The timeline with every step, as a server Weft makes in a cloud has it.
#[allow(clippy::too_many_arguments)] // as `provision_timeline`, whose arguments these are
fn cloud_timeline(
    title: String,
    chips: Vec<String>,
    status: &str,
    has_address: bool,
    edge_pending: bool,
    started_at: Timestamp,
    now: Timestamp,
    events: &[ProgressEvent],
) -> RunTimeline {
    if !events.is_empty() {
        let terminal = provision_terminal(status, edge_pending);
        return timeline_of(RunKind::Provision, title, chips, started_at, now, terminal, events, None);
    }
    let (terminal, active, sub) = match status {
        "provisioning" if !has_address => (None, Some(0), Some("Waiting for the server")),
        "provisioning" | "not installed" => (None, Some(1), Some("Installing the agent")),
        "online" | "active" if edge_pending => (None, Some(2), Some("Connecting edge")),
        "online" | "active" => (Some(Ok(())), None, None),
        "offline" => (Some(Err(())), Some(1), None),
        _ => (None, Some(0), None),
    };
    let mut timeline = timeline_of(RunKind::Provision, title, chips, started_at, now, terminal, &[], sub);
    if let Some(index) = active.filter(|_| terminal.is_none()) {
        for (i, step) in timeline.steps.iter_mut().enumerate() {
            if i < index {
                step.state = StepState::Complete;
                step.sub_status = None;
                step.retry = None;
            } else if i == index {
                step.state = StepState::Active;
                step.sub_status = sub.map(str::to_owned);
            } else {
                step.state = StepState::Pending;
                step.sub_status = None;
                step.retry = None;
            }
        }
        timeline.current_index = index;
    }
    timeline
}

/// A coarse deploy timeline from revision status and an optional wait reason (before log events exist).
#[allow(clippy::too_many_arguments)] // status flags and times are the coarse inputs; keep them named
pub fn deploy_timeline(
    title: String,
    chips: Vec<String>,
    building: bool,
    failed: bool,
    finished_ok: bool,
    waits: Option<&str>,
    started_at: Timestamp,
    now: Timestamp,
) -> RunTimeline {
    let terminal = if failed {
        Some(Err(()))
    } else if finished_ok {
        Some(Ok(()))
    } else if building {
        None
    } else {
        Some(Ok(()))
    };
    let waiting = waits.filter(|w| !w.is_empty()).or(if building { Some("Starting") } else { None });
    timeline_of(RunKind::Deploy, title, chips, started_at, now, terminal, &[], waiting)
}

pub(super) fn blank(kind: RunKind) -> Vec<TimelineStep> {
    kind.defs()
        .iter()
        .map(|(id, name)| TimelineStep {
            id: (*id).to_owned(),
            name: (*name).to_owned(),
            state: StepState::Pending,
            sub_status: None,
            retry_count: 0,
            retry: None,
        })
        .collect()
}

pub(super) fn apply_event(steps: &mut [TimelineStep], event: &ProgressEvent, current_index: &mut usize) {
    let Some(index) = steps.iter().position(|s| s.id == event.step) else {
        return;
    };
    for step in steps.iter_mut().take(index) {
        if step.state != StepState::Failed {
            step.state = StepState::Complete;
            step.sub_status = None;
            step.retry = None;
        }
    }
    if event.done {
        if let Some(step) = steps.get_mut(index) {
            step.state = StepState::Complete;
            step.sub_status = None;
            step.retry = None;
        }
        *current_index = index;
        return;
    }
    let retry = event.retry.as_ref().map(|(reason, attempt)| {
        let attempt = (*attempt).max(1);
        RetryBranch { reason: reason.clone(), attempt }
    });
    activate(steps, index, event.sub_status.as_deref(), retry.as_ref());
    *current_index = index;
}

pub(super) fn activate(
    steps: &mut [TimelineStep],
    index: usize,
    sub_status: Option<&str>,
    retry: Option<&RetryBranch>,
) {
    for (i, step) in steps.iter_mut().enumerate() {
        if i < index && step.state != StepState::Failed {
            step.state = StepState::Complete;
            step.sub_status = None;
            step.retry = None;
        } else if i == index {
            step.state = StepState::Active;
            step.sub_status = sub_status.map(str::to_owned);
            if let Some(branch) = retry {
                step.retry_count = step.retry_count.max(branch.attempt);
                step.retry = Some(branch.clone());
            } else {
                step.retry = None;
            }
        } else if step.state == StepState::Active {
            step.state = StepState::Pending;
            step.sub_status = None;
            step.retry = None;
        }
    }
}

pub(super) fn fail_step(steps: &mut [TimelineStep], index: usize) {
    for (i, step) in steps.iter_mut().enumerate() {
        if i < index && step.state != StepState::Failed {
            step.state = StepState::Complete;
            step.sub_status = None;
            step.retry = None;
        } else if i == index {
            step.state = StepState::Failed;
            step.sub_status = None;
            step.retry = None;
        } else {
            step.state = StepState::Pending;
            step.sub_status = None;
            step.retry = None;
        }
    }
}

fn provision_terminal(status: &str, edge_pending: bool) -> Option<Result<(), ()>> {
    match status {
        "online" | "active" if !edge_pending => Some(Ok(())),
        "offline" => Some(Err(())),
        _ => None,
    }
}
