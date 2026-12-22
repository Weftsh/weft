//! MCP Apps (`ui://`) interactive HTML resources for Weft calculators and live status views.
//! Served over `resources/list` / `resources/read` with `text/html;profile=mcp-app` and restrictive CSP.

use serde_json::{Value, json};

/// MIME type hosts expect for MCP App HTML.
pub const MCP_APP_MIME: &str = "text/html;profile=mcp-app";

/// One interactive UI resource.
#[derive(Debug, Clone, Copy)]
pub struct UiApp {
    pub uri: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub html: &'static str,
}

/// Every UI app this server publishes.
pub const UI_APPS: &[UiApp] = &[
    UiApp {
        uri: "ui://weft/vercel-savings.html",
        name: "vercel-savings",
        summary: "Interactive Vercel Pro vs Weft + droplet savings calculator",
        html: include_str!("mcp_apps/vercel_savings.html"),
    },
    UiApp {
        uri: "ui://weft/vps-size.html",
        name: "vps-size",
        summary: "Interactive VPS sizing calculator",
        html: include_str!("mcp_apps/vps_size.html"),
    },
    UiApp {
        uri: "ui://weft/domain-check.html",
        name: "domain-check",
        summary: "Interactive custom-domain / CAA readiness checker",
        html: include_str!("mcp_apps/domain_check.html"),
    },
    UiApp {
        uri: "ui://weft/deploy-status.html",
        name: "deploy-status",
        summary: "Live deploy and build status view",
        html: include_str!("mcp_apps/deploy_status.html"),
    },
    UiApp {
        uri: "ui://weft/server-status.html",
        name: "server-status",
        summary: "Live server status and hygiene view",
        html: include_str!("mcp_apps/server_status.html"),
    },
];

/// Looks up a UI app by URI.
#[must_use]
pub fn find(uri: &str) -> Option<&'static UiApp> {
    UI_APPS.iter().find(|app| app.uri == uri)
}

/// As an MCP resource list entry (with UI metadata and CSP hygiene).
#[must_use]
pub fn as_resource(app: &UiApp) -> Value {
    json!({
        "uri": app.uri,
        "name": app.name,
        "description": app.summary,
        "mimeType": MCP_APP_MIME,
        "_meta": {
            "ui": {
                "csp": {
                    "resourceDomains": [],
                    "connectDomains": [],
                    "frameDomains": [],
                    "baseUriDomains": ["'self'"]
                }
            }
        }
    })
}

/// `resources/read` contents for a UI app.
#[must_use]
pub fn read_contents(app: &UiApp) -> Value {
    json!({
        "resultType": "complete",
        "contents": [{
            "uri": app.uri,
            "mimeType": MCP_APP_MIME,
            "text": app.html,
            "_meta": {
                "ui": {
                    "csp": {
                        "resourceDomains": [],
                        "connectDomains": [],
                        "frameDomains": [],
                        "baseUriDomains": ["'self'"]
                    }
                }
            }
        }],
        "ttlMs": 300_000,
        "cacheScope": "public"
    })
}

/// Tool `_meta.ui.resourceUri` linking a keyless calculator tool to its MCP App.
#[must_use]
pub fn tool_ui_meta(uri: &str) -> Value {
    json!({ "ui": { "resourceUri": uri } })
}

/// URI for a keyless tool name, when one exists.
#[must_use]
pub fn uri_for_keyless(tool: &str) -> Option<&'static str> {
    match tool {
        "vercel_savings" => Some("ui://weft/vercel-savings.html"),
        "vps_size" => Some("ui://weft/vps-size.html"),
        "domain_check" => Some("ui://weft/domain-check.html"),
        _ => None,
    }
}

/// URI for a long-running operation's status view.
#[must_use]
pub fn uri_for_operation(op_id: &str) -> Option<&'static str> {
    match op_id {
        "deployments.create" | "deployments.list" | "deployments.promote" => {
            Some("ui://weft/deploy-status.html")
        }
        "servers.list" | "servers.create" | "servers.diagnose" | "servers.connect" => {
            Some("ui://weft/server-status.html")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_is_html_with_csp() {
        let banned = ["#f8fafc", "#0f172a", "#cbd5e1", "#7c3aed", "#0d9488", "#0369a1", "#059669", "#b45309"];
        for app in UI_APPS {
            assert!(app.html.contains("<!DOCTYPE html>") || app.html.contains("<html"), "{}", app.uri);
            assert!(
                app.html.contains("Content-Security-Policy") || app.html.contains("sandbox"),
                "{}",
                app.uri
            );
            assert!(
                app.html.contains(r#"name="viewport""#) && app.html.contains("width=device-width"),
                "{} missing viewport meta",
                app.uri
            );
            assert!(app.html.contains("box-sizing: border-box"), "{} missing box-sizing", app.uri);
            assert!(
                app.html.contains("#f4f1ea") && app.html.contains("#1f1e1b") && app.html.contains("#d6cebd"),
                "{} missing Weft design tokens",
                app.uri
            );
            for hex in banned {
                assert!(!app.html.contains(hex), "{} still uses off-system color {hex}", app.uri);
            }
            let resource = as_resource(app);
            assert_eq!(resource["mimeType"], MCP_APP_MIME);
            assert!(resource["_meta"]["ui"]["csp"].is_object());
        }
    }

    #[test]
    fn keyless_tools_link_to_apps() {
        assert_eq!(uri_for_keyless("vercel_savings"), Some("ui://weft/vercel-savings.html"));
        assert_eq!(uri_for_keyless("whoami"), None);
    }
}
