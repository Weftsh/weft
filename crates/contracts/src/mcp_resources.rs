//! MCP `resources/list` and `resources/read` for `ui://` apps and `skill://` skill files.

use serde_json::{Value, json};

use crate::mcp_apps::{self, UiApp};
use crate::mcp_skills::{self, Skill};

/// Lists every resource this server publishes (UI apps + skill files).
#[must_use]
pub fn list_result() -> Value {
    let mut resources: Vec<Value> = mcp_apps::UI_APPS.iter().map(mcp_apps::as_resource).collect();
    for skill in mcp_skills::SKILLS {
        resources.push(json!({
            "uri": skill.uri(),
            "name": skill.name,
            "description": skill.description,
            "mimeType": "text/markdown"
        }));
    }
    json!({
        "resultType": "complete",
        "resources": resources,
        "ttlMs": 300_000,
        "cacheScope": "public"
    })
}

/// Reads one resource by URI, or `None` if unknown.
#[must_use]
pub fn read_result(uri: &str) -> Option<Value> {
    if let Some(app) = mcp_apps::find(uri) {
        return Some(mcp_apps::read_contents(app));
    }
    if let Some(skill) = mcp_skills::find(uri) {
        return Some(mcp_skills::read_contents(skill));
    }
    None
}

/// Whether `uri` is a known resource.
#[must_use]
pub fn known(uri: &str) -> bool {
    mcp_apps::find(uri).is_some() || mcp_skills::find(uri).is_some()
}

/// Typed lookup for callers that need the concrete resource.
#[derive(Debug, Clone, Copy)]
pub enum ResourceKind {
    App(&'static UiApp),
    Skill(&'static Skill),
}

/// Resolves a URI to its kind.
#[must_use]
pub fn resolve(uri: &str) -> Option<ResourceKind> {
    if let Some(app) = mcp_apps::find(uri) {
        return Some(ResourceKind::App(app));
    }
    mcp_skills::find(uri).map(ResourceKind::Skill)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_apps_and_skills() {
        let listed = list_result();
        let resources = listed["resources"].as_array().unwrap();
        assert_eq!(resources.len(), mcp_apps::UI_APPS.len() + mcp_skills::SKILLS.len());
        assert!(resources.iter().any(|r| r["uri"] == "ui://weft/vercel-savings.html"));
        assert!(resources.iter().any(|r| r["uri"].as_str().unwrap().starts_with("skill://")));
    }

    #[test]
    fn reads_known_uris() {
        assert!(read_result("ui://weft/vps-size.html").is_some());
        assert!(read_result("skill://deploy-to-weft/SKILL.md").is_some());
        assert!(read_result("ui://weft/missing.html").is_none());
    }
}
