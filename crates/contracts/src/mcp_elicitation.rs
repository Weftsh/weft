//! MCP elicitation helpers: form and URL modes via Multi Round-Trip Requests (`input_required`).
//! Destructive tools ask for a form confirmation; secrets and billing use URL mode so values never
//! pass through chat. Clients without elicitation get a plain-text fallback, never a hard failure.

use serde_json::{Map, Value, json};
use weft_domain::base64url;

use crate::mcp_annotations;
use crate::{OPERATIONS, Operation};

/// Key used in `inputRequests` / `inputResponses` for a destructive confirmation form.
pub const CONFIRM_KEY: &str = "confirm";
/// Key used for URL-mode elicitation (secrets / billing).
pub const URL_KEY: &str = "open_url";

/// Why a tool call needs elicitation before it may proceed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElicitKind {
    /// Mid-call confirmation for a destructive write (form mode).
    DestructiveConfirm,
    /// Structured choice (region / size) before creating infrastructure (form mode).
    ConfigChoice,
    /// Sensitive value or billing sign-off (URL mode).
    SensitiveUrl,
}

/// Whether `op` should elicit before running, and which kind.
#[must_use]
pub fn kind_for(op: &Operation) -> Option<ElicitKind> {
    if mcp_annotations::for_operation(op).destructive_hint {
        return Some(ElicitKind::DestructiveConfirm);
    }
    match op.id {
        "clouds.connect" | "servers.create" => Some(ElicitKind::ConfigChoice),
        "env.set" | "billing.checkout" | "billing.portal" => Some(ElicitKind::SensitiveUrl),
        _ => None,
    }
}

/// Looks up an operation by MCP tool name.
#[must_use]
pub fn operation_named(name: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|op| op.mcp_tool == name)
}

/// An `input_required` result asking for a form confirmation of a destructive action.
#[must_use]
pub fn destructive_confirm(tool: &str, summary: &str) -> Value {
    let schema = json!({
        "type": "object",
        "properties": {
            "confirm": {
                "type": "boolean",
                "title": "Confirm",
                "description": format!("Type true to confirm: {summary}")
            }
        },
        "required": []
    });
    let request = form_request(
        &format!("Confirm destructive action `{tool}`: {summary}. Set Confirm to continue."),
        &schema,
    );
    let state = state_blob(tool, "destructive");
    input_required(CONFIRM_KEY, &request, &state)
}

/// An `input_required` form for region / server size before provisioning.
#[must_use]
pub fn config_choice(tool: &str, message: &str, field: &str, choices: &[&str]) -> Value {
    let schema = json!({
        "type": "object",
        "properties": {
            field: {
                "type": "string",
                "title": field,
                "description": message,
                "enum": choices
            }
        },
        "required": [field]
    });
    let request = form_request(message, &schema);
    let state = state_blob(tool, "config");
    input_required(CONFIRM_KEY, &request, &state)
}

/// An `input_required` URL elicitation so secrets / billing never pass through chat.
#[must_use]
pub fn sensitive_url(tool: &str, message: &str, url: &str) -> Value {
    let request = json!({
        "method": "elicitation/create",
        "params": {
            "mode": "url",
            "message": message,
            "url": url
        }
    });
    let state = state_blob(tool, "url");
    input_required(URL_KEY, &request, &state)
}

/// Plain-text fallback when the client has no elicitation capability.
#[must_use]
pub fn fallback_message(kind: ElicitKind, tool: &str) -> String {
    match kind {
        ElicitKind::DestructiveConfirm => format!(
            "Refusing `{tool}` without confirmation: this client does not support MCP elicitation. \
             Call again from a client that declares elicitation (form), or confirm in the dashboard / CLI."
        ),
        ElicitKind::ConfigChoice => format!(
            "`{tool}` needs a region or size choice. Pass the arguments explicitly, or use a client \
             with MCP elicitation (form)."
        ),
        ElicitKind::SensitiveUrl => format!(
            "`{tool}` needs a sensitive value or billing sign-off. Open the dashboard / CLI, or use a \
             client with MCP elicitation (url) so secrets never pass through chat."
        ),
    }
}

/// Whether `inputResponses` accepted the confirmation form (`confirm: true` or action accept).
#[must_use]
pub fn accepted_confirm(responses: Option<&Map<String, Value>>) -> bool {
    let Some(entry) = responses.and_then(|r| r.get(CONFIRM_KEY)) else {
        return false;
    };
    if entry.get("action").and_then(Value::as_str) != Some("accept") {
        return false;
    }
    // Boolean confirm, or any config-choice content under the same key.
    if entry.pointer("/content/confirm").is_some() {
        return true;
    }
    entry.get("content").is_some_and(|c| c.as_object().is_some_and(|o| !o.is_empty()))
}

/// Whether the URL elicitation was accepted (user consented to open the link).
#[must_use]
pub fn accepted_url(responses: Option<&Map<String, Value>>) -> bool {
    responses.and_then(|r| r.get(URL_KEY)).and_then(|e| e.get("action")).and_then(Value::as_str)
        == Some("accept")
}

/// Whether `requestState` was minted for `tool` (and has not been structurally tampered with).
#[must_use]
pub fn state_matches(state: Option<&str>, tool: &str) -> bool {
    let Some(raw) = state.and_then(base64url::decode) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<Value>(&raw) else {
        return false;
    };
    value.get("tool").and_then(Value::as_str) == Some(tool)
}

fn form_request(message: &str, requested_schema: &Value) -> Value {
    json!({
        "method": "elicitation/create",
        "params": {
            "mode": "form",
            "message": message,
            "requestedSchema": requested_schema
        }
    })
}

fn input_required(key: &str, request: &Value, request_state: &str) -> Value {
    json!({
        "resultType": "input_required",
        "inputRequests": { key: request },
        "requestState": request_state
    })
}

fn state_blob(tool: &str, purpose: &str) -> String {
    let payload = json!({ "tool": tool, "purpose": purpose });
    base64url::encode(&serde_json::to_vec(&payload).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_project_is_destructive_confirm() {
        let op = operation_named("delete_project").expect("delete_project");
        assert_eq!(kind_for(op), Some(ElicitKind::DestructiveConfirm));
    }

    #[test]
    fn set_env_uses_url_mode() {
        let op = operation_named("set_env").expect("set_env");
        assert_eq!(kind_for(op), Some(ElicitKind::SensitiveUrl));
    }

    #[test]
    fn whoami_needs_no_elicitation() {
        let op = operation_named("whoami").expect("whoami");
        assert_eq!(kind_for(op), None);
    }

    #[test]
    fn confirm_accept_reads_boolean() {
        let responses = json!({
            "confirm": { "action": "accept", "content": { "confirm": true } }
        });
        assert!(accepted_confirm(responses.as_object()));
        let declined = json!({ "confirm": { "action": "decline" } });
        assert!(!accepted_confirm(declined.as_object()));
    }

    #[test]
    fn state_round_trips_tool_name() {
        let state = state_blob("delete_project", "destructive");
        assert!(state_matches(Some(&state), "delete_project"));
        assert!(!state_matches(Some(&state), "remove_server"));
        assert!(!state_matches(Some("not-valid"), "delete_project"));
    }
}
