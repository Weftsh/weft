//! Every operation, once. The control plane routes each, the CLI has a command for each, the MCP server a
//! tool for each.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    /// Stable name: `projects.create`.
    pub id: &'static str,
    pub method: Method,
    /// Path with `{param}` placeholders: `/v1/projects/{name}`.
    pub path: &'static str,
    /// The CLI command's words after `weft`: `["projects", "create"]`.
    pub cli: &'static [&'static str],
    /// The MCP tool's name: `create_project`.
    pub mcp_tool: &'static str,
    /// One line for help text, docs and tool descriptions.
    pub summary: &'static str,
}

pub const OPERATIONS: &[Operation] = &[
    Operation {
        id: "projects.create",
        method: Method::Post,
        path: "/v1/projects",
        cli: &["projects", "create"],
        mcp_tool: "create_project",
        summary: "Create a project that deploys a GitHub repository",
    },
    Operation {
        id: "projects.list",
        method: Method::Get,
        path: "/v1/projects",
        cli: &["projects", "list"],
        mcp_tool: "list_projects",
        summary: "List the team's projects",
    },
    Operation {
        id: "projects.get",
        method: Method::Get,
        path: "/v1/projects/{name}",
        cli: &["projects", "get"],
        mcp_tool: "get_project",
        summary: "Show one project and its URL",
    },
    Operation {
        id: "deployments.create",
        method: Method::Post,
        path: "/v1/projects/{name}/deployments",
        cli: &["deploy"],
        mcp_tool: "deploy",
        summary: "Deploy a branch of a project; production's branch goes live when its build is ready",
    },
    Operation {
        id: "deployments.list",
        method: Method::Get,
        path: "/v1/projects/{name}/deployments",
        cli: &["deployments", "list"],
        mcp_tool: "list_deployments",
        summary: "List a project's deployments, newest first, with the one production serves",
    },
    Operation {
        id: "deployments.promote",
        method: Method::Post,
        path: "/v1/projects/{name}/deployments/{id}/promote",
        cli: &["promote"],
        mcp_tool: "promote_deployment",
        summary: "Point production at a ready deployment, without rebuilding",
    },
    Operation {
        id: "projects.rollback",
        method: Method::Post,
        path: "/v1/projects/{name}/rollback",
        cli: &["rollback"],
        mcp_tool: "rollback",
        summary: "Move production back to the deployment it served before, without rebuilding",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_every_operation_once_on_every_surface() {
        for (i, op) in OPERATIONS.iter().enumerate() {
            for other in OPERATIONS.iter().skip(i + 1) {
                assert_ne!(op.id, other.id);
                assert_ne!(op.cli, other.cli, "{} and {} share a CLI command", op.id, other.id);
                assert_ne!(op.mcp_tool, other.mcp_tool);
                assert!(
                    op.path != other.path || op.method != other.method,
                    "{} and {} share a route",
                    op.id,
                    other.id
                );
            }
            assert!(op.path.starts_with("/v1/"), "{} is not versioned", op.id);
        }
    }
}
