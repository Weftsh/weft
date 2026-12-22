//! MCP elicitation helpers: form and URL modes via Multi Round-Trip Requests (`input_required`).
//! Destructive tools ask for a form confirmation; secrets and billing use URL mode so values never
//! pass through chat. Clients without elicitation get a plain-text fallback, never a hard failure.
//! `requestState` is minted and verified by the control plane (HMAC + expiry + bound args).

use serde_json::{Map, Value, json};

use crate::mcp_annotations;
use crate::mcp_capabilities::ClientCapabilities;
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
    // Only `clouds.connect` elicits region: `servers.create` takes provider alone (region lives on the cloud).
    match op.id {
        "clouds.connect" => Some(ElicitKind::ConfigChoice),
        "env.set" | "billing.checkout" | "billing.portal" => Some(ElicitKind::SensitiveUrl),
        _ => None,
    }
}

/// Looks up an operation by MCP tool name.
#[must_use]
pub fn operation_named(name: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|op| op.mcp_tool == name)
}

/// Required inputs that elicitation may supply later when the client declares form mode.
#[must_use]
pub fn deferred_required(op: &Operation, caps: &ClientCapabilities) -> &'static [&'static str] {
    if !caps.elicitation_form {
        return &[];
    }
    match op.id {
        "clouds.connect" => &["region"],
        _ => &[],
    }
}

/// Argument keys elicitation is allowed to merge into the call after accept.
#[must_use]
pub fn allowed_elicited_keys(op: &Operation) -> &'static [&'static str] {
    match op.id {
        "clouds.connect" => &["region", "size"],
        _ => &[],
    }
}

/// An `input_required` result asking for a form confirmation of a destructive action.
#[must_use]
pub fn destructive_confirm(tool: &str, summary: &str, request_state: &str) -> Value {
    let schema = json!({
        "type": "object",
        "properties": {
            "confirm": {
                "type": "boolean",
                "title": "Confirm",
                "description": format!("Set true to confirm: {summary}")
            }
        },
        "required": ["confirm"]
    });
    let request = form_request(
        &format!("Confirm destructive action `{tool}`: {summary}. Set Confirm to continue."),
        &schema,
    );
    input_required(CONFIRM_KEY, &request, request_state)
}

/// An `input_required` form for region / server size before provisioning.
#[must_use]
pub fn config_choice(
    _tool: &str,
    message: &str,
    field: &str,
    choices: &[&str],
    request_state: &str,
) -> Value {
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
    input_required(CONFIRM_KEY, &request, request_state)
}

/// An `input_required` URL elicitation so secrets / billing never pass through chat.
#[must_use]
pub fn sensitive_url(tool: &str, message: &str, url: &str, request_state: &str) -> Value {
    let _ = tool;
    let request = json!({
        "method": "elicitation/create",
        "params": {
            "mode": "url",
            "message": message,
            "url": url
        }
    });
    input_required(URL_KEY, &request, request_state)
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

/// Destructive confirmation: action accept AND `content.confirm === true` (never mere presence).
#[must_use]
pub fn accepted_destructive(responses: Option<&Map<String, Value>>) -> bool {
    let Some(entry) = responses.and_then(|r| r.get(CONFIRM_KEY)) else {
        return false;
    };
    if entry.get("action").and_then(Value::as_str) != Some("accept") {
        return false;
    }
    entry.pointer("/content/confirm") == Some(&Value::Bool(true))
}

/// Config-choice form: action accept with a non-empty content object (region/size).
#[must_use]
pub fn accepted_config(responses: Option<&Map<String, Value>>) -> bool {
    let Some(entry) = responses.and_then(|r| r.get(CONFIRM_KEY)) else {
        return false;
    };
    if entry.get("action").and_then(Value::as_str) != Some("accept") {
        return false;
    }
    entry.get("content").and_then(Value::as_object).is_some_and(|o| !o.is_empty())
}

/// Whether the URL elicitation was accepted (user consented to open the link).
#[must_use]
pub fn accepted_url(responses: Option<&Map<String, Value>>) -> bool {
    responses.and_then(|r| r.get(URL_KEY)).and_then(|e| e.get("action")).and_then(Value::as_str)
        == Some("accept")
}

/// Claims JSON the control plane HMAC-signs into `requestState`.
/// Bound to tool, purpose, args, expiry, and the owning team + caller so another tenant cannot replay.
#[must_use]
pub fn state_claims(
    tool: &str,
    purpose: &str,
    bound: &Value,
    exp_unix: u64,
    team: &str,
    caller: &str,
) -> Value {
    json!({
        "tool": tool,
        "purpose": purpose,
        "bound": bound,
        "exp": exp_unix,
        "team": team,
        "caller": caller
    })
}

/// Purpose string for each elicit kind.
#[must_use]
pub fn purpose_of(kind: ElicitKind) -> &'static str {
    match kind {
        ElicitKind::DestructiveConfirm => "destructive",
        ElicitKind::ConfigChoice => "config",
        ElicitKind::SensitiveUrl => "url",
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_capabilities::ClientCapabilities;

    #[test]
    fn delete_project_is_destructive_confirm() {
        let op = operation_named("delete_project").expect("delete_project");
        assert_eq!(kind_for(op), Some(ElicitKind::DestructiveConfirm));
    }

    #[test]
    fn remove_server_and_disconnect_cloud_are_destructive() {
        assert_eq!(kind_for(operation_named("remove_server").unwrap()), Some(ElicitKind::DestructiveConfirm));
        assert_eq!(
            kind_for(operation_named("disconnect_cloud").unwrap()),
            Some(ElicitKind::DestructiveConfirm)
        );
    }

    #[test]
    fn set_env_uses_url_mode() {
        let op = operation_named("set_env").expect("set_env");
        assert_eq!(kind_for(op), Some(ElicitKind::SensitiveUrl));
    }

    #[test]
    fn connect_cloud_is_config_choice_create_server_is_not() {
        assert_eq!(kind_for(operation_named("connect_cloud").unwrap()), Some(ElicitKind::ConfigChoice));
        assert_eq!(kind_for(operation_named("create_server").unwrap()), None);
    }

    #[test]
    fn whoami_needs_no_elicitation() {
        let op = operation_named("whoami").expect("whoami");
        assert_eq!(kind_for(op), None);
    }

    #[test]
    fn destructive_requires_confirm_true() {
        let ok = json!({ "confirm": { "action": "accept", "content": { "confirm": true } } });
        assert!(accepted_destructive(ok.as_object()));
        let no = json!({ "confirm": { "action": "accept", "content": { "confirm": false } } });
        assert!(!accepted_destructive(no.as_object()));
        let missing = json!({ "confirm": { "action": "accept", "content": {} } });
        assert!(!accepted_destructive(missing.as_object()));
        let wrong_type = json!({ "confirm": { "action": "accept", "content": { "confirm": "yes" } } });
        assert!(!accepted_destructive(wrong_type.as_object()));
        let declined = json!({ "confirm": { "action": "decline" } });
        assert!(!accepted_destructive(declined.as_object()));
        for tool in ["delete_project", "remove_server", "disconnect_cloud"] {
            assert_eq!(kind_for(operation_named(tool).unwrap()), Some(ElicitKind::DestructiveConfirm));
            assert!(!accepted_destructive(no.as_object()), "{tool} must reject confirm:false");
            assert!(!accepted_destructive(missing.as_object()), "{tool} must reject missing confirm");
            assert!(!accepted_destructive(wrong_type.as_object()), "{tool} must reject non-bool confirm");
        }
    }

    #[test]
    fn destructive_schema_requires_confirm() {
        let asked = destructive_confirm("delete_project", "delete shop", "state");
        let required = &asked["inputRequests"]["confirm"]["params"]["requestedSchema"]["required"];
        assert_eq!(required, &json!(["confirm"]));
    }

    #[test]
    fn config_accept_reads_content_object() {
        let responses = json!({
            "confirm": { "action": "accept", "content": { "region": "nbg1" } }
        });
        assert!(accepted_config(responses.as_object()));
        assert!(!accepted_destructive(responses.as_object()));
    }

    #[test]
    fn deferred_region_only_with_form_caps() {
        let op = operation_named("connect_cloud").unwrap();
        let with_form = ClientCapabilities { elicitation_form: true, ..ClientCapabilities::default() };
        assert_eq!(deferred_required(op, &with_form), &["region"]);
        let legacy = ClientCapabilities::default();
        assert!(deferred_required(op, &legacy).is_empty());
    }
}
