//! A live multi-step run timeline driven only by real status and progress events (decision 0194): no fake
//! percentages. Deploy steps follow the agent's phases; provision steps follow a server's standing.

#[path = "run_timeline_build.rs"]
mod build;

pub use build::{deploy_timeline, provision_timeline};

use crate::time::Timestamp;
use build::{activate, apply_event, blank, fail_step};

/// What kind of run the timeline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Deploy,
    Provision,
}

/// Where one step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Active,
    Complete,
    Failed,
}

/// A progress event from a `weft:progress` log line, or built from status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressEvent {
    /// Step id: `clone`, `build`, `health`, `cutover`, or `create`, `install`, `edge`, `ready`.
    pub step: String,
    pub sub_status: Option<String>,
    /// When present: this step is in an active retry branch (reason, 1-based attempt).
    pub retry: Option<(String, u32)>,
    /// When true: step completed (clears active sub_status/retry; keeps retry count as healed).
    pub done: bool,
    pub at: Timestamp,
}

/// An active curved retry branch on a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryBranch {
    pub reason: String,
    pub attempt: u32,
}

/// One step on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineStep {
    pub id: String,
    pub name: String,
    pub state: StepState,
    /// Only while Active.
    pub sub_status: Option<String>,
    /// For the ↻ N pill after a self-heal.
    pub retry_count: u32,
    /// Active curved branch while retrying.
    pub retry: Option<RetryBranch>,
}

/// A run's timeline as the dashboard draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTimeline {
    pub kind: RunKind,
    pub title: String,
    pub steps: Vec<TimelineStep>,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub chips: Vec<String>,
    /// 0-based index of the active step, or the last completed/failed one.
    pub current_index: usize,
}

const DEPLOY: &[(&str, &str)] =
    &[("clone", "Clone"), ("build", "Build"), ("health", "Health check"), ("cutover", "Cutover & TLS")];

const PROVISION: &[(&str, &str)] = &[
    ("create", "Create droplet"),
    ("install", "Install runtime"),
    ("edge", "Connect edge"),
    ("ready", "Ready"),
];

impl RunKind {
    pub(crate) fn defs(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Deploy => DEPLOY,
            Self::Provision => PROVISION,
        }
    }
}

/// Parse a build/agent log line into a `ProgressEvent` if it is a `weft:progress` marker.
///
/// Format examples:
/// - `weft:progress step=clone`
/// - `weft:progress step=build sub=Installing dependencies`
/// - `weft:progress step=health sub=Waiting on /healthz retry=2 reason=connection refused`
/// - `weft:progress step=health done`
pub fn parse_progress_line(text: &str, at: Timestamp) -> Option<ProgressEvent> {
    let rest = text.trim().strip_prefix("weft:progress")?.trim_start();
    if rest.is_empty() {
        return None;
    }
    let mut step = None;
    let mut sub_status = None;
    let mut reason = None;
    let mut retry = None;
    let mut done = false;
    for (key, value) in fields(rest) {
        match key {
            "step" if !value.is_empty() => step = Some(value.to_owned()),
            "sub" if !value.is_empty() => sub_status = Some(value.to_owned()),
            "reason" if !value.is_empty() => reason = Some(value.to_owned()),
            "retry" => retry = value.parse().ok().filter(|&n: &u32| n >= 1),
            "done" => done = value.is_empty() || value == "1" || value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    let step = step?;
    let retry = match (reason, retry) {
        (Some(reason), Some(attempt)) => Some((reason, attempt)),
        (Some(reason), None) => Some((reason, 1)),
        (None, Some(attempt)) => Some((String::new(), attempt)),
        (None, None) => None,
    };
    Some(ProgressEvent { step, sub_status, retry, done, at })
}

/// Build a timeline from terminal status and ordered events.
///
/// `terminal`: `None` while running; `Some(Ok(()))` finished ok; `Some(Err(()))` failed.
/// On failure, the active/last step becomes Failed. When a step retries then later advances or is
/// marked done without fail: the retry branch collapses and `retry_count` stays.
///
/// `waiting`: coarse hint before any events (e.g. deploy waiting for a server → active clone with that sub_status).
#[allow(clippy::too_many_arguments)] // events, terminal and waiting are the inputs the dashboard needs named
pub fn timeline_of(
    kind: RunKind,
    title: String,
    chips: Vec<String>,
    started_at: Timestamp,
    now: Timestamp,
    terminal: Option<Result<(), ()>>,
    events: &[ProgressEvent],
    waiting: Option<&str>,
) -> RunTimeline {
    let mut steps = blank(kind);
    let mut current_index = 0;
    if events.is_empty() {
        if let Some(sub) = waiting.filter(|s| !s.is_empty()) {
            activate(&mut steps, 0, Some(sub), None);
        } else if terminal.is_none() {
            activate(&mut steps, 0, None, None);
        }
    } else {
        for event in events {
            apply_event(&mut steps, event, &mut current_index);
        }
    }
    match terminal {
        Some(Ok(())) => {
            for step in &mut steps {
                step.state = StepState::Complete;
                step.sub_status = None;
                step.retry = None;
            }
            current_index = steps.len().saturating_sub(1);
        }
        Some(Err(())) => {
            let fail_at = steps
                .iter()
                .rposition(|s| s.state == StepState::Active)
                .or_else(|| steps.iter().rposition(|s| s.state == StepState::Complete))
                .unwrap_or(0);
            fail_step(&mut steps, fail_at);
            current_index = fail_at;
        }
        None => {
            current_index = steps
                .iter()
                .rposition(|s| s.state == StepState::Active)
                .or_else(|| steps.iter().rposition(|s| s.state != StepState::Pending))
                .unwrap_or(0);
        }
    }
    RunTimeline { kind, title, steps, started_at, finished_at: terminal.map(|_| now), chips, current_index }
}

/// Elapsed formatting: `"14s"`, `"1m 05s"`, `"2h 03m"` — freeze when `finished_at` is set by passing it as `end`.
pub fn elapsed_words(started_at: Timestamp, end: Timestamp) -> String {
    let secs = end.since(started_at).as_secs();
    if secs < 60 {
        return format!("{secs}s");
    }
    if secs < 3_600 {
        let minutes = secs / 60;
        let rem = secs % 60;
        return format!("{minutes}m {rem:02}s");
    }
    let hours = secs / 3_600;
    let minutes = (secs % 3_600) / 60;
    format!("{hours}h {minutes:02}m")
}

/// Split `weft:progress` fields: `key=value` pairs (values may hold spaces until the next `key=`), or a bare
/// flag such as `done`.
fn fields(rest: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        i = skip_spaces(bytes, i);
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while matches!(bytes.get(i), Some(b) if *b != b'=' && !b.is_ascii_whitespace()) {
            i += 1;
        }
        let Some(key) = rest.get(key_start..i) else {
            break;
        };
        if bytes.get(i) == Some(&b'=') {
            i += 1;
            let value_start = i;
            while i < bytes.len() {
                if bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
                    let after = skip_spaces(bytes, i + 1);
                    if next_field(bytes, after) {
                        break;
                    }
                }
                i += 1;
            }
            out.push((key, rest.get(value_start..i).unwrap_or("").trim_end()));
        } else {
            out.push((key, ""));
        }
    }
    out
}

fn skip_spaces(bytes: &[u8], mut i: usize) -> usize {
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// True when `start` begins another field: `key=…`, or a bare flag (`done`).
fn next_field(bytes: &[u8], start: usize) -> bool {
    let mut i = start;
    if !bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
        return false;
    }
    let key_start = i;
    while matches!(bytes.get(i), Some(b) if b.is_ascii_alphanumeric() || *b == b'_') {
        i += 1;
    }
    if bytes.get(i) == Some(&b'=') {
        return true;
    }
    bytes.get(key_start..i) == Some(b"done")
}

#[cfg(test)]
#[path = "run_timeline_tests.rs"]
mod tests;
