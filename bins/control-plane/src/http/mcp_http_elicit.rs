//! Mid-call MCP elicitation: form confirmations, config choices, and URL mode for secrets/billing.
//! `requestState` is HMAC-signed with the control plane's app-keys MessageAuth and bound to tool args,
//! team, and caller.

use serde_json::{Map, Value};
use weft_contracts::mcp::ToolCall;
use weft_contracts::mcp_elicitation::{self, ElicitKind};
use weft_contracts::mcp_request::{check_inputs, writes};
use weft_domain::base64url;
use weft_ports::MessageAuth;

use super::mcp_tasks_store::TaskOwner;
use crate::state::{AppState, Stores};

const STATE_TTL_SECS: u64 = 600;

/// When the client must answer an `input_required` round before the tool may run.
pub(super) fn maybe_elicit<S: Stores>(
    state: &AppState<S>,
    owner: &TaskOwner,
    call: &ToolCall,
) -> Option<Value> {
    let kind = mcp_elicitation::kind_for(call.op)?;
    let responses = call.input_responses.as_ref();
    let state_ok = verify_request_state(state, owner, call, kind);
    match kind {
        ElicitKind::DestructiveConfirm => {
            if state_ok && mcp_elicitation::accepted_destructive(responses) {
                return None;
            }
            // Legacy clients (no form elicitation): proceed as before so initialize-era tools keep working.
            if !call.capabilities.elicitation_form {
                return None;
            }
            let token = mint_request_state(state, owner, call, kind);
            Some(mcp_elicitation::destructive_confirm(call.op.mcp_tool, call.op.summary, &token))
        }
        ElicitKind::ConfigChoice => {
            if state_ok && mcp_elicitation::accepted_config(responses) {
                return None;
            }
            if call.arguments.contains_key("region") {
                return None;
            }
            if !call.capabilities.elicitation_form {
                return None;
            }
            let token = mint_request_state(state, owner, call, kind);
            Some(mcp_elicitation::config_choice(
                call.op.mcp_tool,
                "Choose a region for this cloud account",
                "region",
                &["nbg1", "fsn1", "hel1", "ash", "hil", "sin", "fra1", "nyc1", "sfo3", "ams3"],
                &token,
            ))
        }
        ElicitKind::SensitiveUrl => {
            if state_ok && mcp_elicitation::accepted_url(responses) {
                return None;
            }
            if !call.capabilities.elicitation_url {
                return None;
            }
            // Dashboard URLs come from public_url — never the MCP host.
            let base = state.public_url.trim_end_matches('/');
            let path = match call.op.id {
                "billing.checkout" | "billing.portal" => "/billing",
                _ => "/env",
            };
            let url = format!("{base}{path}");
            let token = mint_request_state(state, owner, call, kind);
            Some(mcp_elicitation::sensitive_url(
                call.op.mcp_tool,
                "Open Weft to enter this sensitive value or complete billing. Secrets never pass through chat.",
                &url,
                &token,
            ))
        }
    }
}

/// Merge only allowlisted elicited keys into tool arguments, then re-validate with `check_inputs`.
pub(super) fn apply_elicited_fields(call: &mut ToolCall) -> Result<(), Value> {
    if let Some(responses) = call.input_responses.as_ref()
        && let Some(content) = responses
            .get(mcp_elicitation::CONFIRM_KEY)
            .and_then(|e| e.get("content"))
            .and_then(Value::as_object)
    {
        let allowed = mcp_elicitation::allowed_elicited_keys(call.op);
        for (key, value) in content {
            if key == "confirm" {
                continue;
            }
            if !allowed.contains(&key.as_str()) {
                continue;
            }
            // Also require the key on the operation's declared inputs.
            if !call.op.inputs.iter().any(|i| i.name == key.as_str()) {
                continue;
            }
            call.arguments.insert(key.clone(), value.clone());
        }
    }
    check_inputs(call.op.mcp_tool, call.op.inputs, writes(call.op), &call.arguments)
}

fn mint_request_state<S: Stores>(
    state: &AppState<S>,
    owner: &TaskOwner,
    call: &ToolCall,
    kind: ElicitKind,
) -> String {
    let now = state.clock.now().as_millis() / 1000;
    let claims = mcp_elicitation::state_claims(
        call.op.mcp_tool,
        mcp_elicitation::purpose_of(kind),
        &Value::Object(call.arguments.clone()),
        now.saturating_add(STATE_TTL_SECS),
        &owner.team,
        &owner.caller,
    );
    sign_claims(state.app_keys.as_ref(), &claims)
}

fn verify_request_state<S: Stores>(
    state: &AppState<S>,
    owner: &TaskOwner,
    call: &ToolCall,
    kind: ElicitKind,
) -> bool {
    let Some(raw) = call.request_state.as_deref() else {
        return false;
    };
    let Some(claims) = open_claims(state.app_keys.as_ref(), raw) else {
        return false;
    };
    if claims.get("tool").and_then(Value::as_str) != Some(call.op.mcp_tool) {
        return false;
    }
    if claims.get("purpose").and_then(Value::as_str) != Some(mcp_elicitation::purpose_of(kind)) {
        return false;
    }
    if claims.get("team").and_then(Value::as_str) != Some(owner.team.as_str()) {
        return false;
    }
    if claims.get("caller").and_then(Value::as_str) != Some(owner.caller.as_str()) {
        return false;
    }
    let Some(exp) = claims.get("exp").and_then(Value::as_u64) else {
        return false;
    };
    if state.clock.now().as_millis() / 1000 > exp {
        return false;
    }
    let exact = matches!(kind, ElicitKind::DestructiveConfirm | ElicitKind::SensitiveUrl);
    bound_matches(claims.get("bound"), &call.arguments, exact)
}

fn bound_matches(bound: Option<&Value>, args: &Map<String, Value>, exact: bool) -> bool {
    let Some(bound) = bound.and_then(Value::as_object) else {
        return false;
    };
    if exact && bound.len() != args.len() {
        return false;
    }
    bound.iter().all(|(k, v)| args.get(k) == Some(v))
}

fn sign_claims(auth: &dyn MessageAuth, claims: &Value) -> String {
    let bytes = serde_json::to_vec(claims).unwrap_or_default();
    let sig = auth.sign(&bytes);
    format!("{}.{}", base64url::encode(&bytes), base64url::encode(&sig))
}

fn open_claims(auth: &dyn MessageAuth, token: &str) -> Option<Value> {
    let (payload_b64, sig_b64) = token.split_once('.')?;
    let payload = base64url::decode(payload_b64)?;
    let sig = base64url::decode(sig_b64)?;
    if !auth.verify(&payload, &sig) {
        return None;
    }
    serde_json::from_slice(&payload).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use weft_adapter_crypto::HmacSha256;
    use weft_contracts::mcp_elicitation;

    #[test]
    fn forged_request_state_fails_verify() {
        let auth = HmacSha256::ephemeral();
        let claims = mcp_elicitation::state_claims(
            "delete_project",
            "destructive",
            &json!({ "name": "shop" }),
            9_999_999_999,
            "team_a",
            "member:alice",
        );
        let good = sign_claims(&auth, &claims);
        assert!(open_claims(&auth, &good).is_some());
        let forged = format!(
            "{}.{}",
            base64url::encode(
                &serde_json::to_vec(&mcp_elicitation::state_claims(
                    "delete_project",
                    "destructive",
                    &json!({ "name": "other" }),
                    9_999_999_999,
                    "team_a",
                    "member:alice",
                ))
                .unwrap()
            ),
            good.split_once('.').unwrap().1
        );
        assert!(open_claims(&auth, &forged).is_none());
    }

    #[test]
    fn bound_requires_exact_keys_when_asked() {
        let bound = json!({ "name": "shop" });
        let mut args = Map::new();
        args.insert("name".into(), json!("shop"));
        assert!(bound_matches(Some(&bound), &args, true));
        args.insert("extra".into(), json!("x"));
        assert!(!bound_matches(Some(&bound), &args, true));
        assert!(bound_matches(Some(&bound), &args, false));
    }

    #[test]
    fn state_claims_include_team_and_caller() {
        let claims = mcp_elicitation::state_claims(
            "delete_project",
            "destructive",
            &json!({ "name": "shop" }),
            9_999_999_999,
            "team_a",
            "member:alice",
        );
        assert_eq!(claims["team"], "team_a");
        assert_eq!(claims["caller"], "member:alice");
        assert_eq!(claims["tool"], "delete_project");
        assert_eq!(claims["bound"]["name"], "shop");
    }
}
