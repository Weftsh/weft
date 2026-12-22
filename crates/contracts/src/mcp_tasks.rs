//! MCP Tasks extension shapes (`io.modelcontextprotocol/tasks`): async handles for long-running
//! tools (deploys, builds, server provisioning). Pure types and JSON builders; the control plane
//! holds the in-memory task store and performs the work.

use serde_json::{Map, Value, json};

use crate::Operation;

/// Default TTL for a task (one hour).
pub const DEFAULT_TTL_MS: u64 = 3_600_000;
/// Suggested poll interval (five seconds).
pub const DEFAULT_POLL_MS: u64 = 5_000;

/// Operations that SHOULD become tasks when the client declares the tasks extension.
#[must_use]
pub fn is_long_running(op: &Operation) -> bool {
    matches!(
        op.id,
        "deployments.create"
            | "servers.create"
            | "servers.connect"
            | "servers.install"
            | "clouds.connect"
            | "import.vercel"
    )
}

/// A `CreateTaskResult` (`resultType: "task"`) for a newly created working task.
#[must_use]
pub fn create_task_result(
    task_id: &str,
    status_message: &str,
    created_at: &str,
    ttl_ms: u64,
    poll_interval_ms: u64,
) -> Value {
    json!({
        "resultType": "task",
        "taskId": task_id,
        "status": "working",
        "statusMessage": status_message,
        "createdAt": created_at,
        "lastUpdatedAt": created_at,
        "ttlMs": ttl_ms,
        "pollIntervalMs": poll_interval_ms
    })
}

/// A `tasks/get` result for a working task.
#[must_use]
pub fn working_get(
    task_id: &str,
    status_message: &str,
    created_at: &str,
    last_updated_at: &str,
    ttl_ms: u64,
    poll_interval_ms: u64,
) -> Value {
    json!({
        "resultType": "complete",
        "taskId": task_id,
        "status": "working",
        "statusMessage": status_message,
        "createdAt": created_at,
        "lastUpdatedAt": last_updated_at,
        "ttlMs": ttl_ms,
        "pollIntervalMs": poll_interval_ms
    })
}

/// A `tasks/get` result for a completed task (includes the original CallToolResult shape).
#[must_use]
pub fn completed_get(
    task_id: &str,
    status_message: &str,
    created_at: &str,
    last_updated_at: &str,
    ttl_ms: u64,
    result: &Value,
) -> Value {
    json!({
        "resultType": "complete",
        "taskId": task_id,
        "status": "completed",
        "statusMessage": status_message,
        "createdAt": created_at,
        "lastUpdatedAt": last_updated_at,
        "ttlMs": ttl_ms,
        "result": result
    })
}

/// A `tasks/get` result for a failed task (JSON-RPC error during execution).
#[must_use]
pub fn failed_get(
    task_id: &str,
    status_message: &str,
    created_at: &str,
    last_updated_at: &str,
    ttl_ms: u64,
    error: &Value,
) -> Value {
    json!({
        "resultType": "complete",
        "taskId": task_id,
        "status": "failed",
        "statusMessage": status_message,
        "createdAt": created_at,
        "lastUpdatedAt": last_updated_at,
        "ttlMs": ttl_ms,
        "error": error
    })
}

/// A `tasks/get` result for a cancelled task.
#[must_use]
pub fn cancelled_get(
    task_id: &str,
    status_message: &str,
    created_at: &str,
    last_updated_at: &str,
    ttl_ms: u64,
) -> Value {
    json!({
        "resultType": "complete",
        "taskId": task_id,
        "status": "cancelled",
        "statusMessage": status_message,
        "createdAt": created_at,
        "lastUpdatedAt": last_updated_at,
        "ttlMs": ttl_ms
    })
}

/// Empty acknowledgement for `tasks/update` / `tasks/cancel`.
#[must_use]
pub fn ack() -> Value {
    json!({ "resultType": "complete" })
}

/// JSON-RPC error when the client did not declare the tasks extension but a task was required.
#[must_use]
pub fn missing_tasks_capability() -> Value {
    json!({
        "code": -32021,
        "message": "Missing required client capability",
        "data": {
            "requiredCapabilities": {
                "extensions": { "io.modelcontextprotocol/tasks": {} }
            }
        }
    })
}

/// Reads `taskId` from `tasks/*` params.
#[must_use]
pub fn task_id(params: Option<&Value>) -> Option<&str> {
    params.and_then(|p| p.get("taskId")).and_then(Value::as_str)
}

/// Reads `inputResponses` from a `tasks/update` params object.
#[must_use]
pub fn update_responses(params: Option<&Value>) -> Option<&Map<String, Value>> {
    params.and_then(|p| p.get("inputResponses")).and_then(Value::as_object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OPERATIONS;

    #[test]
    fn deploy_and_server_create_are_long_running() {
        for id in [
            "deployments.create",
            "servers.create",
            "servers.connect",
            "servers.install",
            "clouds.connect",
            "import.vercel",
        ] {
            let op = OPERATIONS.iter().find(|o| o.id == id).unwrap_or_else(|| panic!("{id}"));
            assert!(is_long_running(op), "{id}");
        }
        let whoami = OPERATIONS.iter().find(|o| o.mcp_tool == "whoami").unwrap();
        assert!(!is_long_running(whoami));
    }

    #[test]
    fn create_task_result_sets_discriminator() {
        let result = create_task_result("task_1", "Building", "2026-07-28T00:00:00Z", 60_000, 5_000);
        assert_eq!(result["resultType"], "task");
        assert_eq!(result["status"], "working");
        assert_eq!(result["taskId"], "task_1");
    }
}
