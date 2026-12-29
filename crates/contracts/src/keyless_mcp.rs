//! Keyless MCP tools: stateless Weft calculators and checkers at `/v1/mcp/keyless` (decision 0213).
//! Each tool POSTs to the matching `/api/tools/*` route. Inputs declare an explicit JSON type — never
//! heuristic string→number coercion (that mistyped string fields and numeric project names).

use serde_json::{Map, Value, json};

use crate::Method;
use crate::mcp_annotations::{self, Annotations};

/// How a keyless tool input is typed in the MCP schema and when building the `/api/tools/*` body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonType {
    String,
    Number,
    Boolean,
    /// A JSON object or array (or a string that parses as one).
    Json,
}

impl JsonType {
    #[must_use]
    pub const fn as_schema_type(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Json => "object",
        }
    }
}

/// One input a keyless tool takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeylessInput {
    pub name: &'static str,
    pub summary: &'static str,
    pub required: bool,
    pub json_type: JsonType,
}

/// One keyless tool: its MCP name, the HTTP path it reaches, and its typed inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeylessTool {
    pub name: &'static str,
    /// What a person reads in place of the name, as an operation's is (`Operation::title`).
    pub title: &'static str,
    pub summary: &'static str,
    /// Control-plane path, e.g. `/api/tools/vercel-savings`.
    pub path: &'static str,
    pub method: Method,
    pub inputs: &'static [KeylessInput],
}

impl KeylessTool {
    #[must_use]
    pub fn annotations(self) -> Annotations {
        mcp_annotations::keyless_read_only(self.title)
    }

    /// As an MCP `tools/list` entry.
    #[must_use]
    pub fn as_mcp_tool(self) -> Value {
        let properties: Map<String, Value> = self
            .inputs
            .iter()
            .map(|input| {
                (
                    input.name.to_owned(),
                    json!({ "type": input.json_type.as_schema_type(), "description": input.summary }),
                )
            })
            .collect();
        let required: Vec<&str> = self.inputs.iter().filter(|i| i.required).map(|i| i.name).collect();
        json!({
            "name": self.name,
            "title": self.title,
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

/// Every keyless tool `/v1/mcp/keyless` offers without a token.
pub const KEYLESS_TOOLS: &[KeylessTool] = &[
    KeylessTool {
        name: "vercel_savings",
        title: "Estimate savings over Vercel",
        summary: "Estimate monthly Vercel Pro spend vs Weft + a DigitalOcean droplet (keyless)",
        path: "/api/tools/vercel-savings",
        method: Method::Post,
        inputs: &[
            KeylessInput {
                name: "team_seats",
                summary: "Vercel Pro seats",
                required: true,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "monthly_bandwidth_gb",
                summary: "Monthly bandwidth in GB",
                required: true,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "function_gb_hours",
                summary: "Function GB-hours this month",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "function_invocations",
                summary: "Function invocations this month",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "image_optimizations",
                summary: "Image optimizations this month",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "build_minutes",
                summary: "Build minutes this month",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "server_count",
                summary: "Override Weft server count",
                required: false,
                json_type: JsonType::Number,
            },
        ],
    },
    KeylessTool {
        name: "vercel_json_check",
        title: "Check a vercel.json file",
        summary: "Check a vercel.json (or platform.json) for Weft compatibility (keyless)",
        path: "/api/tools/vercel-json-check",
        method: Method::Post,
        inputs: &[KeylessInput {
            name: "vercel_json",
            summary: "The vercel.json / platform.json document (object or JSON string)",
            required: true,
            json_type: JsonType::Json,
        }],
    },
    KeylessTool {
        name: "vps_size",
        title: "Recommend a server size",
        summary: "Recommend a DigitalOcean droplet size and Weft monthly cost from traffic and stack (keyless)",
        path: "/api/tools/vps-size",
        method: Method::Post,
        inputs: &[
            KeylessInput {
                name: "framework",
                summary: "App framework (next, node, static, dockerfile, other)",
                required: true,
                json_type: JsonType::String,
            },
            KeylessInput {
                name: "productions",
                summary: "Number of production apps (1–100)",
                required: true,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "previews",
                summary: "Number of preview apps (0–500)",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "monthly_bandwidth_gb",
                summary: "Monthly bandwidth in GB",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "database",
                summary: "none or managed-postgres",
                required: false,
                json_type: JsonType::String,
            },
        ],
    },
    KeylessTool {
        name: "nextjs_dockerfile",
        title: "Write a Next.js Dockerfile",
        summary: "Generate a production Next.js standalone Dockerfile for Weft / Buildah (keyless)",
        path: "/api/tools/nextjs-dockerfile",
        method: Method::Post,
        inputs: &[
            KeylessInput {
                name: "package_manager",
                summary: "npm, pnpm, or yarn (default npm)",
                required: false,
                json_type: JsonType::String,
            },
            KeylessInput {
                name: "node_major",
                summary: "Node major version: 20 or 22 (default 22)",
                required: false,
                json_type: JsonType::Number,
            },
            KeylessInput {
                name: "output",
                summary: "Output mode (standalone)",
                required: false,
                json_type: JsonType::String,
            },
        ],
    },
    KeylessTool {
        name: "domain_check",
        title: "Check a domain's DNS",
        summary: "Check custom-domain readiness for Weft (CNAME/ALIAS, CAA, HTTPS) (keyless)",
        path: "/api/tools/domain-check",
        method: Method::Post,
        inputs: &[KeylessInput {
            name: "domain",
            summary: "The custom hostname to check (e.g. www.example.com)",
            required: true,
            json_type: JsonType::String,
        }],
    },
];

/// The keyless tool with this MCP name, if any.
#[must_use]
pub fn find(name: &str) -> Option<&'static KeylessTool> {
    KEYLESS_TOOLS.iter().find(|tool| tool.name == name)
}

/// Build the `/api/tools/*` JSON body from MCP arguments using each input's declared type.
pub fn body_from_arguments(tool: &KeylessTool, arguments: &Map<String, Value>) -> Result<Value, String> {
    let mut body = Map::new();
    for input in tool.inputs {
        let Some(value) = arguments.get(input.name) else { continue };
        body.insert(input.name.to_owned(), coerce(input, value)?);
    }
    Ok(Value::Object(body))
}

fn coerce(input: &KeylessInput, value: &Value) -> Result<Value, String> {
    match input.json_type {
        JsonType::String => match value {
            Value::String(s) => Ok(Value::String(s.clone())),
            _ => Err(format!("`{}` must be a string: {}", input.name, input.summary)),
        },
        JsonType::Boolean => match value {
            Value::Bool(_) => Ok(value.clone()),
            _ => Err(format!("`{}` must be a boolean: {}", input.name, input.summary)),
        },
        JsonType::Number => number_value(input, value),
        JsonType::Json => match value {
            Value::Object(_) | Value::Array(_) => Ok(value.clone()),
            Value::String(s) => serde_json::from_str(s)
                .map_err(|_| format!("`{}` must be a JSON object or array: {}", input.name, input.summary)),
            _ => Err(format!("`{}` must be a JSON object or array: {}", input.name, input.summary)),
        },
    }
}

fn number_value(input: &KeylessInput, value: &Value) -> Result<Value, String> {
    let bad = || format!("`{}` must be a finite number: {}", input.name, input.summary);
    match value {
        Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => Ok(value.clone()),
        Value::String(s) => {
            let text = s.trim();
            if text.eq_ignore_ascii_case("nan")
                || text.eq_ignore_ascii_case("inf")
                || text.eq_ignore_ascii_case("+inf")
                || text.eq_ignore_ascii_case("-inf")
                || text.eq_ignore_ascii_case("infinity")
                || text.eq_ignore_ascii_case("+infinity")
                || text.eq_ignore_ascii_case("-infinity")
            {
                return Err(bad());
            }
            if let Ok(n) = text.parse::<u64>() {
                return Ok(json!(n));
            }
            let n: f64 = text.parse().map_err(|_| bad())?;
            if !n.is_finite() {
                return Err(bad());
            }
            Ok(json!(n))
        }
        _ => Err(bad()),
    }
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

    #[test]
    fn node_major_stays_a_number_and_package_manager_stays_a_string() {
        let dockerfile = find("nextjs_dockerfile").unwrap();
        let body = body_from_arguments(
            dockerfile,
            json!({"node_major": "20", "package_manager": "pnpm"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(body["node_major"], json!(20));
        assert_eq!(body["package_manager"], json!("pnpm"));

        let domain = find("domain_check").unwrap();
        let body =
            body_from_arguments(domain, json!({"domain": "www.example.com"}).as_object().unwrap()).unwrap();
        assert_eq!(body["domain"], json!("www.example.com"));
    }

    #[test]
    fn rejects_nan_and_inf_numeric_strings() {
        let tool = find("vps_size").unwrap();
        for bad in ["NaN", "inf", "Infinity", "-inf"] {
            let err = body_from_arguments(
                tool,
                json!({"framework": "next", "productions": bad}).as_object().unwrap(),
            )
            .unwrap_err();
            assert!(err.contains("finite number"), "{bad}: {err}");
        }
    }

    #[test]
    fn schema_types_match_declared_json_types() {
        let tool = find("nextjs_dockerfile").unwrap();
        let schema = tool.as_mcp_tool();
        assert_eq!(schema["inputSchema"]["properties"]["node_major"]["type"], "number");
        assert_eq!(schema["inputSchema"]["properties"]["package_manager"]["type"], "string");
        let savings = find("vercel_savings").unwrap();
        assert_eq!(savings.as_mcp_tool()["inputSchema"]["properties"]["team_seats"]["type"], "number");
    }

    #[test]
    fn string_fields_never_coerce_a_json_number() {
        // PR #78: never heuristically turn a string-typed MCP argument into a number (or accept one).
        let tool = find("nextjs_dockerfile").unwrap();
        let err =
            body_from_arguments(tool, json!({"package_manager": 123, "node_major": 20}).as_object().unwrap())
                .unwrap_err();
        assert!(err.contains("must be a string"), "{err}");
        assert!(err.contains("package_manager"), "{err}");
    }
}
