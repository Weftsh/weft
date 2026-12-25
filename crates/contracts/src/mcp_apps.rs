//! The pages a chat can show in place of a tool's plain answer (MCP Apps, `ui://`): the calculators' where nobody has
//! signed in, and what a team's deployments and servers are doing where somebody has. Each is one document with nothing
//! outside it. What a tool answered may hold what anybody wrote, so a page puts it down as text alone, and its own policy
//! runs none but its own two scripts, by their sums, whatever the chat that shows it lets through (decision 0238).

use serde_json::{Value, json};

use crate::mcp::Surface;
use crate::{OPERATIONS, read_only};

/// The type a chat knows such a page by.
pub const MIME: &str = "text/html;profile=mcp-app";

/// One page.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub uri: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    /// The tools whose answers it draws.
    pub draws: &'static [&'static str],
    pub html: &'static str,
}

/// A whole page: its title, its own part and its own script, whose sum is beside it. A test holds the sums to the files.
macro_rules! page {
    ($title:literal, $body:literal, $script:literal, $sum:literal) => {
        concat!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n",
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n",
            "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; ",
            "style-src 'sha256-wfvvpjdc+TxPE9nbQa5Mbx/K7Mgypdp1B0RnsqMC65o='; ",
            "script-src 'sha256-NP0GNeY/1Dct2RxqfPfFKvSUGpS+cQQ3TMKK1beUfic=' 'sha256-",
            $sum,
            "'; connect-src 'none'; form-action 'none'; base-uri 'none'\">\n",
            "<title>",
            $title,
            "</title>\n<style>",
            include_str!("mcp_apps/page.css"),
            "</style>\n</head>\n<body>\n<main>\n",
            include_str!($body),
            "</main>\n<script>",
            include_str!("mcp_apps/bridge.js"),
            "</script>\n<script>",
            include_str!($script),
            "</script>\n</body>\n</html>\n"
        )
    };
}

/// The calculators', which answer anyone.
const FOR_ANYONE: &[Page] = &[
    Page {
        uri: "ui://weft/vercel-savings.html",
        name: "vercel-savings",
        summary: "What a month on Vercel Pro costs, beside Weft and its server",
        draws: &["vercel_savings"],
        html: page!(
            "What you would save",
            "mcp_apps/vercel_savings.html",
            "mcp_apps/vercel_savings.js",
            "l9H//ey03RewdXvEQD+BLjeqMqxxgAWG8Si+atwz4x0="
        ),
    },
    Page {
        uri: "ui://weft/vps-size.html",
        name: "vps-size",
        summary: "How big a server a team's apps need, and what it costs",
        draws: &["vps_size"],
        html: page!(
            "How big a server",
            "mcp_apps/vps_size.html",
            "mcp_apps/vps_size.js",
            "FykAmoPBkT/KaMWOP5J34srSmnNBNyzDV4we3FvgCQI="
        ),
    },
    Page {
        uri: "ui://weft/domain-check.html",
        name: "domain-check",
        summary: "The DNS records a domain needs before it reaches an app",
        draws: &["domain_check"],
        html: page!(
            "What a domain needs",
            "mcp_apps/domain_check.html",
            "mcp_apps/domain_check.js",
            "Zw99C8iTEgvSsFyajDZntY4CbW1BcGOGp6DZjefRGhk="
        ),
    },
];

/// What a team's own apps and servers are doing.
const FOR_A_TEAM: &[Page] = &[
    Page {
        uri: "ui://weft/deploy-status.html",
        name: "deploy-status",
        summary: "What a project's deployments are doing",
        draws: &["deploy", "list_deployments", "promote_deployment", "rollback"],
        html: page!(
            "Deployments",
            "mcp_apps/deploy_status.html",
            "mcp_apps/deploy_status.js",
            "mRFv38z+pnMxgTisSdQwIrdqdeESnsVl7MSTBw69QDg="
        ),
    },
    Page {
        uri: "ui://weft/server-status.html",
        name: "server-status",
        summary: "What a team's servers are doing",
        draws: &["list_servers"],
        html: page!(
            "Servers",
            "mcp_apps/server_status.html",
            "mcp_apps/server_status.js",
            "SwHv4AQlam7MCY8rBt2z2CoUroXBxpCDVO0lhhm+WTE="
        ),
    },
];

/// The pages `surface` has: each draws a tool offered beside it, the one its own button calls among them.
pub(crate) fn on(surface: Surface) -> impl Iterator<Item = &'static Page> {
    let pages = if surface == Surface::Keyless { FOR_ANYONE } else { FOR_A_TEAM };
    pages.iter().filter(move |page| surface != Surface::Reader || page.draws.iter().any(|tool| read(tool)))
}

/// Whether a client that only reads is offered `tool`.
fn read(tool: &str) -> bool {
    OPERATIONS.iter().any(|op| op.mcp_tool == tool && read_only::reads(op))
}

pub(crate) fn at(uri: &str, surface: Surface) -> Option<&'static Page> {
    on(surface).find(|page| page.uri == uri)
}

/// The page that draws what `tool` answers.
pub(crate) fn drawing(tool: &str, surface: Surface) -> Option<&'static Page> {
    on(surface).find(|page| page.draws.contains(&tool))
}

/// What a page asks of the chat that shows it: to reach nothing.
fn nothing_outside() -> Value {
    json!({ "ui": { "csp": { "connectDomains": [], "resourceDomains": [] }, "prefersBorder": false } })
}

pub(crate) fn as_resource(page: &Page) -> Value {
    json!({
        "uri": page.uri,
        "name": page.name,
        "description": page.summary,
        "mimeType": MIME,
        "_meta": nothing_outside()
    })
}

pub(crate) fn contents(page: &Page) -> Value {
    json!({ "uri": page.uri, "mimeType": MIME, "text": page.html, "_meta": nothing_outside() })
}

#[cfg(test)]
#[path = "mcp_apps_tests.rs"]
mod tests;
