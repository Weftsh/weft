//! `server/discover` for protocol `2026-07-28`: advertises supported versions (including legacy
//! handshake versions) and capabilities so modern clients negotiate without breaking `initialize`.

use serde_json::{Value, json};

use crate::VERSION;
use crate::mcp::{PROTOCOL_VERSIONS, modern_capabilities};

/// Cache TTL for discovery (one hour).
pub const DISCOVER_TTL_MS: u64 = 3_600_000;

/// `server/discover` result: modern + legacy versions, tools/resources/extensions.
#[must_use]
pub fn result() -> Value {
    json!({
        "resultType": "complete",
        "supportedVersions": PROTOCOL_VERSIONS,
        "capabilities": modern_capabilities(),
        "_meta": {
            "io.modelcontextprotocol/serverInfo": {
                "name": "weft",
                "version": VERSION,
                "title": "Weft Deploy",
                "websiteUrl": "https://weft.sh"
            }
        },
        "instructions": "Weft Deploy: deploy GitHub repos to servers you bring. Use skills for deploy and migration playbooks. Destructive tools elicit confirmation when the client supports it; long-running deploys and provisioning return MCP tasks when the client declares io.modelcontextprotocol/tasks. Calculators and status views are also ui:// MCP Apps.",
        "ttlMs": DISCOVER_TTL_MS,
        "cacheScope": "public"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertises_2026_07_28_and_legacy_versions() {
        let discovered = result();
        let versions = discovered["supportedVersions"].as_array().unwrap();
        assert!(versions.iter().any(|v| v == "2026-07-28"));
        assert!(versions.iter().any(|v| v == "2025-11-25"));
        assert!(versions.iter().any(|v| v == "2025-06-18"));
        assert_eq!(discovered["resultType"], "complete");
        assert!(discovered["capabilities"]["tools"].is_object());
        assert!(discovered["capabilities"]["resources"].is_object());
        assert!(discovered["capabilities"]["extensions"]["io.modelcontextprotocol/tasks"].is_object());
        assert!(discovered["capabilities"]["extensions"]["io.modelcontextprotocol/skills"].is_object());
        assert!(discovered["capabilities"]["extensions"]["io.modelcontextprotocol/ui"].is_object());
    }
}
