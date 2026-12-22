//! In-memory MCP task store for long-running tools/call work (deploys, provisioning).
//! Tasks are process-local: fine for a single control-plane instance; polling resumes by taskId.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use weft_contracts::mcp_tasks::{self, DEFAULT_POLL_MS, DEFAULT_TTL_MS};

/// Shared task store hung off AppState for `/v1/mcp`.
#[derive(Clone, Default)]
pub(super) struct TaskStore {
    inner: Arc<Mutex<HashMap<String, Task>>>,
}

#[derive(Debug, Clone)]
struct Task {
    status: Status,
    status_message: String,
    created_at: String,
    last_updated_at: String,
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

impl TaskStore {
    /// Create a working task and return its CreateTaskResult JSON.
    pub(super) fn create(&self, status_message: &str) -> Value {
        let task_id = format!("task_{}", next_id());
        let now = now_rfc3339();
        let task = Task {
            status: Status::Working,
            status_message: status_message.to_owned(),
            created_at: now.clone(),
            last_updated_at: now.clone(),
            ttl_ms: DEFAULT_TTL_MS,
            poll_interval_ms: DEFAULT_POLL_MS,
            result: None,
            error: None,
        };
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).insert(task_id.clone(), task);
        mcp_tasks::create_task_result(&task_id, status_message, &now, DEFAULT_TTL_MS, DEFAULT_POLL_MS)
    }

    /// Mark a task completed with a CallToolResult-shaped value.
    pub(super) fn complete(&self, task_id: &str, result: Value) {
        self.update(task_id, |task| {
            task.status = Status::Completed;
            task.status_message = "done".into();
            task.result = Some(result);
            task.last_updated_at = now_rfc3339();
        });
    }

    /// Mark a task failed with a JSON-RPC error object.
    pub(super) fn fail(&self, task_id: &str, message: &str) {
        self.update(task_id, |task| {
            task.status = Status::Failed;
            task.status_message = message.to_owned();
            task.error = Some(json!({ "code": -32000, "message": message }));
            task.last_updated_at = now_rfc3339();
        });
    }

    /// Cooperative cancel.
    pub(super) fn cancel(&self, task_id: &str) -> bool {
        let mut changed = false;
        self.update(task_id, |task| {
            if matches!(task.status, Status::Working) {
                task.status = Status::Cancelled;
                task.status_message = "cancelled".into();
                task.last_updated_at = now_rfc3339();
                changed = true;
            }
        });
        changed
    }

    /// `tasks/get` (or `tasks/result`) body, or `None` if unknown.
    pub(super) fn get(&self, task_id: &str) -> Option<Value> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let task = guard.get(task_id)?;
        Some(match task.status {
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
                let error =
                    task.error.clone().unwrap_or_else(|| json!({ "code": -32000, "message": "failed" }));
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
        })
    }

    /// Completed CallToolResult for `tasks/result`, or an error payload while still working.
    pub(super) fn result_only(&self, task_id: &str) -> Option<Result<Value, Value>> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let task = guard.get(task_id)?;
        Some(match task.status {
            Status::Completed => Ok(task.result.clone().unwrap_or(Value::Null)),
            Status::Failed => {
                Err(task.error.clone().unwrap_or_else(|| json!({ "code": -32000, "message": "failed" })))
            }
            Status::Cancelled => Err(json!({ "code": -32000, "message": "task was cancelled" })),
            Status::Working => Err(json!({ "code": -32000, "message": "task is still working" })),
        })
    }

    fn update(&self, task_id: &str, f: impl FnOnce(&mut Task)) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(task) = guard.get_mut(task_id) {
            f(task);
        }
    }
}

fn now_rfc3339() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs();
    // Compact UTC timestamp without chrono dependency in this binary path.
    format!("{secs}")
}

fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_complete_and_get() {
        let store = TaskStore::default();
        let created = store.create("Building shop");
        let id = created["taskId"].as_str().unwrap().to_owned();
        assert_eq!(created["status"], "working");
        store.complete(&id, json!({ "content": [{ "type": "text", "text": "ok" }], "isError": false }));
        let got = store.get(&id).unwrap();
        assert_eq!(got["status"], "completed");
        assert_eq!(got["result"]["isError"], false);
        assert!(matches!(store.result_only(&id), Some(Ok(_))));
    }

    #[test]
    fn cancel_while_working() {
        let store = TaskStore::default();
        let id = store.create("Provisioning")["taskId"].as_str().unwrap().to_owned();
        assert!(store.cancel(&id));
        assert_eq!(store.get(&id).unwrap()["status"], "cancelled");
    }
}
