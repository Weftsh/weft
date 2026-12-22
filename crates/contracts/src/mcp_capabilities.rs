//! Per-request MCP client capabilities from `params._meta["io.modelcontextprotocol/clientCapabilities"]`
//! (protocol `2026-07-28`). Read on every `tools/call`: support can change call to call.

use serde_json::Value;

/// What the client said it can do on this request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientCapabilities {
    /// Form-mode elicitation (empty `elicitation: {}` counts as form-only).
    pub elicitation_form: bool,
    /// URL-mode elicitation for secrets and out-of-band flows.
    pub elicitation_url: bool,
    /// MCP Tasks extension (`io.modelcontextprotocol/tasks`).
    pub tasks: bool,
    /// MCP Apps / UI extension (`io.modelcontextprotocol/ui`).
    pub ui: bool,
    /// Skills over MCP (`io.modelcontextprotocol/skills`).
    pub skills: bool,
}

impl ClientCapabilities {
    /// Whether any elicitation mode is available.
    #[must_use]
    pub const fn elicitation(self) -> bool {
        self.elicitation_form || self.elicitation_url
    }
}

/// Reads client capabilities from a JSON-RPC `params` object (or `None` when absent).
#[must_use]
pub fn from_params(params: Option<&Value>) -> ClientCapabilities {
    let Some(caps) = params
        .and_then(|p| p.get("_meta"))
        .and_then(|m| m.get("io.modelcontextprotocol/clientCapabilities"))
        .and_then(Value::as_object)
    else {
        return ClientCapabilities::default();
    };

    let (elicitation_form, elicitation_url) = match caps.get("elicitation") {
        Some(Value::Object(elicitation)) if elicitation.is_empty() => (true, false),
        Some(Value::Object(elicitation)) => {
            (elicitation.contains_key("form") || elicitation.is_empty(), elicitation.contains_key("url"))
        }
        Some(Value::Bool(true)) => (true, false),
        _ => (false, false),
    };

    let extensions = caps.get("extensions").and_then(Value::as_object);
    let has_ext = |id: &str| extensions.is_some_and(|ext| ext.contains_key(id));

    ClientCapabilities {
        elicitation_form,
        elicitation_url,
        tasks: has_ext("io.modelcontextprotocol/tasks"),
        ui: has_ext("io.modelcontextprotocol/ui"),
        skills: has_ext("io.modelcontextprotocol/skills"),
    }
}

/// `params.inputResponses` map, if the client is answering a prior `input_required` round.
#[must_use]
pub fn input_responses(params: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    params.and_then(|p| p.get("inputResponses")).and_then(Value::as_object)
}

/// Opaque `params.requestState` echoed from a prior `input_required` result.
#[must_use]
pub fn request_state(params: Option<&Value>) -> Option<&str> {
    params.and_then(|p| p.get("requestState")).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_elicitation_object_means_form_only() {
        let params = json!({"_meta": {"io.modelcontextprotocol/clientCapabilities": {"elicitation": {}}}});
        let caps = from_params(Some(&params));
        assert!(caps.elicitation_form && !caps.elicitation_url);
    }

    #[test]
    fn form_and_url_modes_and_extensions() {
        let params = json!({
            "_meta": {
                "io.modelcontextprotocol/clientCapabilities": {
                    "elicitation": { "form": {}, "url": {} },
                    "extensions": {
                        "io.modelcontextprotocol/tasks": {},
                        "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] },
                        "io.modelcontextprotocol/skills": { "directoryRead": true }
                    }
                }
            }
        });
        let caps = from_params(Some(&params));
        assert!(caps.elicitation_form && caps.elicitation_url && caps.tasks && caps.ui && caps.skills);
    }

    #[test]
    fn missing_meta_is_no_capabilities() {
        assert_eq!(from_params(Some(&json!({"name": "deploy"}))), ClientCapabilities::default());
        assert_eq!(from_params(None), ClientCapabilities::default());
    }
}
