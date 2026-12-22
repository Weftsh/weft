//! Mid-call MCP elicitation: form confirmations, config choices, and URL mode for secrets/billing.

use serde_json::Value;
use weft_contracts::mcp::ToolCall;
use weft_contracts::mcp_elicitation::{self, ElicitKind};

use crate::state::{AppState, Stores};

/// When the client must answer an `input_required` round before the tool may run.
pub(super) fn maybe_elicit<S: Stores>(state: &AppState<S>, call: &ToolCall) -> Option<Value> {
    let kind = mcp_elicitation::kind_for(call.op)?;
    let responses = call.input_responses.as_ref();
    let state_ok = mcp_elicitation::state_matches(call.request_state.as_deref(), call.op.mcp_tool);
    match kind {
        ElicitKind::DestructiveConfirm => {
            if state_ok && mcp_elicitation::accepted_confirm(responses) {
                return None;
            }
            // Legacy clients (no form elicitation): proceed as before so initialize-era tools keep working.
            if !call.capabilities.elicitation_form {
                return None;
            }
            Some(mcp_elicitation::destructive_confirm(call.op.mcp_tool, call.op.summary))
        }
        ElicitKind::ConfigChoice => {
            if state_ok && mcp_elicitation::accepted_confirm(responses) {
                return None;
            }
            if call.arguments.contains_key("region") || call.arguments.contains_key("size") {
                return None;
            }
            if !call.capabilities.elicitation_form {
                return None;
            }
            Some(mcp_elicitation::config_choice(
                call.op.mcp_tool,
                "Choose a region for this server",
                "region",
                &["nbg1", "fsn1", "hel1", "ash", "hil", "sin", "fra1", "nyc1", "sfo3", "ams3"],
            ))
        }
        ElicitKind::SensitiveUrl => {
            if state_ok && mcp_elicitation::accepted_url(responses) {
                return None;
            }
            if !call.capabilities.elicitation_url {
                return None;
            }
            let base = state.mcp_url.as_deref().unwrap_or(state.public_url.as_str());
            let path = match call.op.id {
                "billing.checkout" | "billing.portal" => "/billing",
                _ => "/env",
            };
            let url = format!("{base}{path}");
            Some(mcp_elicitation::sensitive_url(
                call.op.mcp_tool,
                "Open Weft to enter this sensitive value or complete billing. Secrets never pass through chat.",
                &url,
            ))
        }
    }
}

/// Merge accepted form content (region/size) into tool arguments when present.
pub(super) fn apply_elicited_fields(call: &mut ToolCall) {
    let Some(responses) = call.input_responses.as_ref() else {
        return;
    };
    let Some(content) =
        responses.get(mcp_elicitation::CONFIRM_KEY).and_then(|e| e.get("content")).and_then(Value::as_object)
    else {
        return;
    };
    for (key, value) in content {
        if key == "confirm" {
            continue;
        }
        call.arguments.insert(key.clone(), value.clone());
    }
}
