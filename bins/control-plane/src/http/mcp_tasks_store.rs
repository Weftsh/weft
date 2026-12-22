//! In-memory MCP task store for long-running tools/call work (deploys, provisioning).
//! Hung off `AppState` so each control-plane instance scopes tasks by team and caller.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::task::JoinHandle;
use weft_contracts::mcp_tasks::{self, DEFAULT_POLL_MS, DEFAULT_TTL_MS};
use weft_ports::Tokens;

/// Soft per-team retention (working + terminal). Terminals are evicted first; working is never aborted.
const MAX_PER_TEAM: usize = 64;
/// Process-wide ceiling: only terminal tasks are evicted to free space; working tasks are never touched.
const MAX_GLOBAL: usize = 512;

/// Who created a task: team + caller identity (member / agent / app / operator).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct TaskOwner {
    pub team: String,
    pub caller: String,
}

/// Shared task store on `AppState` for `/v1/mcp`.
#[derive(Clone, Default)]
pub(crate) struct TaskStore {
    inner: Arc<Mutex<StoreInner>>,
}

#[derive(Default)]
struct StoreInner {
    tasks: HashMap<String, Task>,
    handles: HashMap<String, JoinHandle<()>>,
}

#[derive(Debug, Clone)]
struct Task {
    owner: TaskOwner,
    status: Status,
    status_message: String,
    created_at: String,
    last_updated_at: String,
    created_secs: u64,
    ttl_ms: u64,
    poll_interval_ms: u64,
    result: Option<Value>,
    error: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Working,
    Completed,
    Failed,
    Cancelled,
}

impl Status {
    fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

impl TaskStore {
    /// Create a working task owned by `owner`, or a capacity error if this team's (or the store's) cap is full.
    /// Never aborts another team's — or any — `Working` task to make room.
    pub(super) fn create(
        &self,
        owner: &TaskOwner,
        status_message: &str,
        tokens: &dyn Tokens,
    ) -> Result<Value, String> {
        let task_id = format!("task_{}", tokens.issue());
        let created_secs = unix_secs();
        let now = rfc3339_from_secs(created_secs);
        let task = Task {
            owner: owner.clone(),
            status: Status::Working,
            status_message: status_message.to_owned(),
            created_at: now.clone(),
            last_updated_at: now.clone(),
            created_secs,
            ttl_ms: DEFAULT_TTL_MS,
            poll_interval_ms: DEFAULT_POLL_MS,
            result: None,
            error: None,
        };
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_terminals(&mut guard, created_secs, Some(&owner.team));
        let team_total = guard.tasks.values().filter(|t| t.owner.team == owner.team).count();
        if team_total >= MAX_PER_TEAM {
            return Err(format!(
                "task capacity reached for this team ({MAX_PER_TEAM} retained); cancel or wait for older tasks to finish"
            ));
        }
        if guard.tasks.len() >= MAX_GLOBAL {
            return Err(format!(
                "task capacity reached on this control plane ({MAX_GLOBAL} retained); retry shortly"
            ));
        }
        guard.tasks.insert(task_id.clone(), task);
        Ok(mcp_tasks::create_task_result(&task_id, status_message, &now, DEFAULT_TTL_MS, DEFAULT_POLL_MS))
    }

    /// Remember the background work so cancel can abort it.
    pub(super) fn track(&self, task_id: &str, handle: JoinHandle<()>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.tasks.get(task_id).is_some_and(|t| t.status == Status::Working) {
            guard.handles.insert(task_id.to_owned(), handle);
        } else {
            handle.abort();
        }
    }

    /// Mark completed unless already terminal (cancelled/failed/completed).
    pub(super) fn complete(&self, task_id: &str, result: Value) -> bool {
        self.finish(task_id, |task| {
            task.status = Status::Completed;
            task.status_message = "done".into();
            task.result = Some(result);
        })
    }

    /// Mark failed unless already terminal.
    pub(super) fn fail(&self, task_id: &str, message: &str) -> bool {
        self.finish(task_id, |task| {
            task.status = Status::Failed;
            task.status_message = message.to_owned();
            task.error = Some(json!({ "code": -32000, "message": message }));
        })
    }

    /// Cooperative cancel: terminal Cancelled, abort in-flight work.
    pub(super) fn cancel(&self, owner: &TaskOwner, task_id: &str) -> Option<bool> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_terminals(&mut guard, unix_secs(), Some(&owner.team));
        let task = guard.tasks.get_mut(task_id)?;
        if &task.owner != owner {
            return None;
        }
        let changed = if task.status == Status::Working {
            task.status = Status::Cancelled;
            task.status_message = "cancelled".into();
            task.last_updated_at = now_rfc3339();
            true
        } else {
            false
        };
        if let Some(handle) = guard.handles.remove(task_id) {
            handle.abort();
        }
        Some(changed)
    }

    /// `tasks/get` body for this owner, or `None` if unknown / not theirs.
    pub(super) fn get(&self, owner: &TaskOwner, task_id: &str) -> Option<Value> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_terminals(&mut guard, unix_secs(), Some(&owner.team));
        let task = guard.tasks.get(task_id)?;
        if &task.owner != owner {
            return None;
        }
        Some(view(task_id, task))
    }

    /// Completed CallToolResult for `tasks/result`, scoped to owner.
    pub(super) fn result_only(&self, owner: &TaskOwner, task_id: &str) -> Option<Result<Value, Value>> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_terminals(&mut guard, unix_secs(), Some(&owner.team));
        let task = guard.tasks.get(task_id)?;
        if &task.owner != owner {
            return None;
        }
        Some(match task.status {
            Status::Completed => Ok(task.result.clone().unwrap_or(Value::Null)),
            Status::Failed => {
                Err(task.error.clone().unwrap_or_else(|| json!({ "code": -32000, "message": "failed" })))
            }
            Status::Cancelled => Err(json!({ "code": -32000, "message": "task was cancelled" })),
            Status::Working => Err(json!({ "code": -32000, "message": "task is still working" })),
        })
    }

    fn finish(&self, task_id: &str, apply: impl FnOnce(&mut Task)) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.handles.remove(task_id);
        let Some(task) = guard.tasks.get_mut(task_id) else {
            return false;
        };
        if task.status.is_terminal() {
            return false;
        }
        apply(task);
        task.last_updated_at = now_rfc3339();
        true
    }
}

fn view(task_id: &str, task: &Task) -> Value {
    match task.status {
        Status::Working => mcp_tasks::working_get(
            task_id,
            &task.status_message,
            &task.created_at,
            &task.last_updated_at,
            task.ttl_ms,
            task.poll_interval_ms,
        ),
        Status::Completed => {
            let result = task.result.clone().unwrap_or(Value::Null);
            mcp_tasks::completed_get(
                task_id,
                &task.status_message,
                &task.created_at,
                &task.last_updated_at,
                task.ttl_ms,
                &result,
            )
        }
        Status::Failed => {
            let error = task.error.clone().unwrap_or_else(|| json!({ "code": -32000, "message": "failed" }));
            mcp_tasks::failed_get(
                task_id,
                &task.status_message,
                &task.created_at,
                &task.last_updated_at,
                task.ttl_ms,
                &error,
            )
        }
        Status::Cancelled => mcp_tasks::cancelled_get(
            task_id,
            &task.status_message,
            &task.created_at,
            &task.last_updated_at,
            task.ttl_ms,
        ),
    }
}

/// Drop expired terminal tasks, then drop oldest terminals for `team` and globally until under caps.
/// Never removes or aborts a `Working` task.
fn prune_terminals(inner: &mut StoreInner, now_secs: u64, team: Option<&str>) {
    let expired: Vec<String> = inner
        .tasks
        .iter()
        .filter(|(_, t)| t.status.is_terminal() && now_secs.saturating_sub(t.created_secs) * 1000 >= t.ttl_ms)
        .map(|(id, _)| id.clone())
        .collect();
    for id in expired {
        drop_terminal(inner, &id);
    }
    if let Some(team) = team {
        while team_count(inner, team) >= MAX_PER_TEAM {
            let Some(id) = oldest_terminal(inner, Some(team)) else {
                break;
            };
            drop_terminal(inner, &id);
        }
    }
    while inner.tasks.len() >= MAX_GLOBAL {
        let Some(id) = oldest_terminal(inner, None) else {
            break;
        };
        drop_terminal(inner, &id);
    }
}

fn team_count(inner: &StoreInner, team: &str) -> usize {
    inner.tasks.values().filter(|t| t.owner.team == team).count()
}

fn oldest_terminal(inner: &StoreInner, team: Option<&str>) -> Option<String> {
    inner
        .tasks
        .iter()
        .filter(|(_, t)| t.status.is_terminal() && team.is_none_or(|team| t.owner.team == team))
        .min_by_key(|(_, t)| t.created_secs)
        .map(|(id, _)| id.clone())
}

fn drop_terminal(inner: &mut StoreInner, id: &str) {
    let Some(task) = inner.tasks.get(id) else {
        return;
    };
    if !task.status.is_terminal() {
        return;
    }
    inner.handles.remove(id);
    inner.tasks.remove(id);
}

fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

fn now_rfc3339() -> String {
    rfc3339_from_secs(unix_secs())
}

/// UTC RFC 3339 (`2026-07-28T00:00:00Z`) from Unix seconds (Howard Hinnant civil-from-days).
pub(super) fn rfc3339_from_secs(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let h = tod / 3600;
    let min = (tod % 3600) / 60;
    let s = tod % 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64 + era * 400) as i32;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
#[path = "mcp_tasks_store_tests.rs"]
mod tests;
