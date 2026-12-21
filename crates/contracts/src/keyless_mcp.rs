//! Keyless MCP tools: stateless Weft calculators and checkers, callable without a token on `mcp.weft.sh`.
//! Each tool POSTs to the matching `/api/tools/*` route (decision 0208).

use serde_json::{Map, Value, json};

use crate::mcp_annotations::{self, Annotations};
use crate::{Input, Method};

/// One keyless tool: its MCP name, the HTTP path it reaches, and its inputs (all JSON body fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeylessTool {
    pub name: &'static str,
    pub summary: &'static str,
    /// Control-plane path, e.g. `/api/tools/vercel-savings`.
    pub path: &'static str,
    pub method: Method,
    pub inputs: &'static [Input],
}

impl KeylessTool {
    #[must_use]
    pub fn annotations(self) -> Annotations {
        mcp_annotations::keyless_read_only()
    }

    /// As an MCP `tools/list` entry.
    #[must_use]
    pub fn as_mcp_tool(self) -> Value {
        let properties: Map<String, Value> = self
            .inputs
            .iter()
            .map(|input| {
                let kind = if input.flag { "boolean" } else { "string" };
                (input.name.to_owned(), json!({ "type": kind, "description": input.summary }))
            })
            .collect();
        let required: Vec<&str> = self.inputs.iter().filter(|i| i.required).map(|i| i.name).collect();
        json!({
            "name": self.name,
            "description": self.summary,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            },
            "annotations": self.annotations().as_json()
        })
    }
}

/// Every keyless tool `mcp.weft.sh` offers without a token.
pub const KEYLESS_TOOLS: &[KeylessTool] = &[
    KeylessTool {
        name: "vercel_savings",
        summary: "Estimate monthly Vercel Pro spend vs Weft + a DigitalOcean droplet (keyless)",
        path: "/api/tools/vercel-savings",
        method: Method::Post,
        inputs: &[
            Input {
                name: "team_seats",
                summary: "Vercel Pro seats (integer as text)",
                required: true,
                flag: false,
            },
            Input {
                name: "monthly_bandwidth_gb",
                summary: "Monthly bandwidth in GB (number as text)",
                required: true,
                flag: false,
            },
            Input {
                name: "function_gb_hours",
                summary: "Function GB-hours this month (number as text)",
                required: false,
                flag: false,
            },
            Input {
                name: "function_invocations",
                summary: "Function invocations this month (number as text)",
                required: false,
                flag: false,
            },
            Input {
                name: "image_optimizations",
                summary: "Image optimizations this month (number as text)",
                required: false,
                flag: false,
            },
            Input {
                name: "build_minutes",
                summary: "Build minutes this month (number as text)",
                required: false,
                flag: false,
            },
            Input {
                name: "server_count",
                summary: "Override Weft server count (integer as text)",
                required: false,
                flag: false,
            },
        ],
    },
    KeylessTool {
        name: "vercel_json_check",
        summary: "Check a vercel.json (or platform.json) for Weft compatibility (keyless)",
        path: "/api/tools/vercel-json-check",
        method: Method::Post,
        inputs: &[Input {
            name: "vercel_json",
            summary: "The vercel.json / platform.json document as a JSON string (or object fields)",
            required: true,
            flag: false,
        }],
    },
    KeylessTool {
        name: "vps_size",
        summary: "Recommend a DigitalOcean droplet size and Weft monthly cost from traffic and stack (keyless)",
        path: "/api/tools/vps-size",
        method: Method::Post,
        inputs: &[
            Input {
                name: "framework",
                summary: "App framework (nextjs, astro, remix, nuxt, other)",
                required: true,
                flag: false,
            },
            Input {
                name: "monthly_requests",
                summary: "Expected monthly HTTP requests (number as text)",
                required: true,
                flag: false,
            },
            Input {
                name: "has_database",
                summary: "Whether the app uses a database (true or false)",
                required: false,
                flag: true,
            },
            Input {
                name: "apps_on_server",
                summary: "How many apps share this server (integer as text, default 1)",
                required: false,
                flag: false,
            },
        ],
    },
    KeylessTool {
        name: "nextjs_dockerfile",
        summary: "Generate a production Next.js standalone Dockerfile for Weft / Buildah (keyless)",
        path: "/api/tools/nextjs-dockerfile",
        method: Method::Post,
        inputs: &[
            Input {
                name: "node_version",
                summary: "Node major version (18, 20, or 22; default 22)",
                required: false,
                flag: false,
            },
            Input {
                name: "package_manager",
                summary: "npm, pnpm, yarn, or bun (default npm)",
                required: false,
                flag: false,
            },
            Input {
                name: "app_dir",
                summary: "App directory inside the repo (default .)",
                required: false,
                flag: false,
            },
        ],
    },
    KeylessTool {
        name: "domain_check",
        summary: "Check custom-domain readiness for Weft (CNAME/ALIAS, CAA, HTTPS) (keyless)",
        path: "/api/tools/domain-check",
        method: Method::Post,
        inputs: &[
            Input {
                name: "domain",
                summary: "The custom hostname to check (e.g. www.example.com)",
                required: true,
                flag: false,
            },
            Input {
                name: "project",
                summary: "Weft project name the domain should reach (optional)",
                required: false,
                flag: false,
            },
        ],
    },
];

/// The keyless tool with this MCP name, if any.
#[must_use]
pub fn find(name: &str) -> Option<&'static KeylessTool> {
    KEYLESS_TOOLS.iter().find(|tool| tool.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_keyless_tools_with_read_only_annotations() {
        assert_eq!(KEYLESS_TOOLS.len(), 5);
        for tool in KEYLESS_TOOLS {
            let listed = tool.as_mcp_tool();
            assert_eq!(listed["annotations"]["readOnlyHint"], true, "{}", tool.name);
            assert_eq!(listed["annotations"]["openWorldHint"], false, "{}", tool.name);
            assert!(listed["inputSchema"]["properties"].is_object(), "{}", tool.name);
        }
    }

    #[test]
    fn finds_by_name() {
        assert_eq!(find("vercel_savings").map(|t| t.path), Some("/api/tools/vercel-savings"));
        assert!(find("deploy").is_none());
    }
}
