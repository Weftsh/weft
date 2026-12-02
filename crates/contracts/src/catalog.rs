//! Every operation, once, as `OPERATIONS`: the control plane routes each, the CLI has a command for each,
//! the MCP server a tool for each. Adding one here is how a new action starts.

use crate::operations::{Input, Method, Operation};

const ENV_KEY: Input = Input {
    name: "key",
    summary: "The variable's name: letters, digits and `_`, such as DATABASE_URL",
    required: true,
};

const LOGIN: Input = Input { name: "login", summary: "A GitHub login, such as octocat", required: true };

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true };

const ROOT_DIRECTORY: Input = Input {
    name: "root_directory",
    summary: "Where in the repository the project lives, such as web/site; empty for the repository's root",
    required: false,
};

pub const OPERATIONS: &[Operation] = &[
    Operation {
        id: "projects.create",
        method: Method::Post,
        path: "/v1/projects",
        cli: &["projects", "create"],
        mcp_tool: "create_project",
        summary: "Create a project that deploys a GitHub repository",
        inputs: &[
            Input {
                name: "name",
                summary: "The project's name: lowercase letters, digits, single hyphens",
                required: true,
            },
            Input { name: "repo", summary: "The GitHub repository, as owner/name", required: true },
            ROOT_DIRECTORY,
        ],
    },
    Operation {
        id: "import.vercel",
        method: Method::Post,
        path: "/v1/import/vercel",
        cli: &["import", "vercel"],
        mcp_tool: "import_from_vercel",
        summary: "Move a project from Vercel: its repository, root directory, variables and domains; what cannot \
                  carry over is named",
        inputs: &[
            Input { name: "vercel_project", summary: "The Vercel project's name or id", required: true },
            Input {
                name: "vercel_token",
                summary: "A Vercel token that can read the project, used for this import and never kept",
                required: true,
            },
            Input {
                name: "vercel_team",
                summary: "The Vercel team the project is under, if any",
                required: false,
            },
            Input {
                name: "name",
                summary: "The Weft project to make or add to [default: Vercel's name]",
                required: false,
            },
        ],
    },
    Operation {
        id: "projects.list",
        method: Method::Get,
        path: "/v1/projects",
        cli: &["projects", "list"],
        mcp_tool: "list_projects",
        summary: "List the team's projects",
        inputs: &[],
    },
    Operation {
        id: "projects.get",
        method: Method::Get,
        path: "/v1/projects/{name}",
        cli: &["projects", "get"],
        mcp_tool: "get_project",
        summary: "Show one project and its URL",
        inputs: &[PROJECT],
    },
    Operation {
        id: "projects.update",
        method: Method::Put,
        path: "/v1/projects/{name}",
        cli: &["projects", "update"],
        mcp_tool: "update_project",
        summary: "Change a project's settings; they apply from its next deploy",
        inputs: &[PROJECT, ROOT_DIRECTORY],
    },
    Operation {
        id: "deployments.create",
        method: Method::Post,
        path: "/v1/projects/{name}/deployments",
        cli: &["deploy"],
        mcp_tool: "deploy",
        summary: "Deploy a branch of a project; production's branch goes live when its build is ready",
        inputs: &[
            PROJECT,
            Input {
                name: "branch",
                summary: "The branch to deploy (default: the production branch)",
                required: false,
            },
            Input {
                name: "commit",
                summary: "The commit to deploy (default: the branch's latest)",
                required: false,
            },
        ],
    },
    Operation {
        id: "deployments.list",
        method: Method::Get,
        path: "/v1/projects/{name}/deployments",
        cli: &["deployments", "list"],
        mcp_tool: "list_deployments",
        summary: "List a project's deployments, newest first, with the one production serves",
        inputs: &[PROJECT],
    },
    Operation {
        id: "deployments.promote",
        method: Method::Post,
        path: "/v1/projects/{name}/deployments/{id}/promote",
        cli: &["promote"],
        mcp_tool: "promote_deployment",
        summary: "Point production at a ready deployment, without rebuilding",
        inputs: &[PROJECT, Input { name: "id", summary: "The deployment's id", required: true }],
    },
    Operation {
        id: "projects.rollback",
        method: Method::Post,
        path: "/v1/projects/{name}/rollback",
        cli: &["rollback"],
        mcp_tool: "rollback",
        summary: "Move production back to the deployment it served before, without rebuilding",
        inputs: &[PROJECT],
    },
    Operation {
        id: "env.list",
        method: Method::Get,
        path: "/v1/projects/{name}/env",
        cli: &["env", "list"],
        mcp_tool: "list_env",
        summary: "List a project's environment variables and the environments each is set for, never their values",
        inputs: &[PROJECT],
    },
    Operation {
        id: "env.set",
        method: Method::Put,
        path: "/v1/projects/{name}/env/{key}",
        cli: &["env", "set"],
        mcp_tool: "set_env",
        summary: "Set an environment variable for production, previews or both; it applies from the next deploy",
        inputs: &[
            PROJECT,
            ENV_KEY,
            Input { name: "value", summary: "The value, kept encrypted", required: true },
            Input {
                name: "environments",
                summary: "production, preview, or both comma-separated (default: both)",
                required: false,
            },
        ],
    },
    Operation {
        id: "env.unset",
        method: Method::Delete,
        path: "/v1/projects/{name}/env/{key}",
        cli: &["env", "unset"],
        mcp_tool: "unset_env",
        summary: "Remove an environment variable from every environment; it applies from the next deploy",
        inputs: &[PROJECT, ENV_KEY],
    },
    Operation {
        id: "env.pull",
        method: Method::Get,
        path: "/v1/projects/{name}/env/values/{environment}",
        cli: &["env", "pull"],
        mcp_tool: "pull_env",
        summary: "Show every environment variable's value in one environment, as a .env file",
        inputs: &[PROJECT, Input { name: "environment", summary: "production or preview", required: true }],
    },
    Operation {
        id: "domains.add",
        method: Method::Post,
        path: "/v1/projects/{name}/domains",
        cli: &["domains", "add"],
        mcp_tool: "add_domain",
        summary: "Add a custom domain to a project: production answers on it once its DNS points at the server",
        inputs: &[
            PROJECT,
            Input { name: "domain", summary: "The domain, such as www.example.com", required: true },
        ],
    },
    Operation {
        id: "domains.list",
        method: Method::Get,
        path: "/v1/projects/{name}/domains",
        cli: &["domains", "list"],
        mcp_tool: "list_domains",
        summary: "List a project's custom domains",
        inputs: &[PROJECT],
    },
    Operation {
        id: "domains.remove",
        method: Method::Delete,
        path: "/v1/projects/{name}/domains/{domain}",
        cli: &["domains", "remove"],
        mcp_tool: "remove_domain",
        summary: "Remove a custom domain from a project; it stops answering",
        inputs: &[PROJECT, Input { name: "domain", summary: "The domain to remove", required: true }],
    },
    Operation {
        id: "bypass.create",
        method: Method::Post,
        path: "/v1/projects/{name}/bypass-tokens",
        cli: &["bypass", "create"],
        mcp_tool: "create_bypass_token",
        summary: "Make a token that opens a project's protected previews from CI, Playwright or an agent; shown once",
        inputs: &[
            PROJECT,
            Input {
                name: "scope",
                summary: "previews (the default), or previews-and-production",
                required: false,
            },
        ],
    },
    Operation {
        id: "bypass.list",
        method: Method::Get,
        path: "/v1/projects/{name}/bypass-tokens",
        cli: &["bypass", "list"],
        mcp_tool: "list_bypass_tokens",
        summary: "List a project's bypass tokens (their ids and scopes; tokens are never shown again)",
        inputs: &[PROJECT],
    },
    Operation {
        id: "bypass.revoke",
        method: Method::Delete,
        path: "/v1/projects/{name}/bypass-tokens/{id}",
        cli: &["bypass", "revoke"],
        mcp_tool: "revoke_bypass_token",
        summary: "Revoke a bypass token; routers refuse it from their next refresh",
        inputs: &[
            PROJECT,
            Input { name: "id", summary: "The token's id, from `weft bypass list`", required: true },
        ],
    },
    Operation {
        id: "logs.get",
        method: Method::Get,
        path: "/v1/projects/{name}/logs",
        cli: &["logs"],
        mcp_tool: "get_logs",
        summary: "Read what a project's processes printed, every process in one stream, with secrets redacted",
        inputs: &[
            PROJECT,
            Input {
                name: "after",
                summary: "Only lines after this one (a `seq`, or `next` from the last read), to follow the stream",
                required: false,
            },
            Input {
                name: "lines",
                summary: "How many lines at most (default 100, at most 1000)",
                required: false,
            },
        ],
    },
    Operation {
        id: "auth.whoami",
        method: Method::Get,
        path: "/v1/me",
        cli: &["whoami"],
        mcp_tool: "whoami",
        summary: "Say who the API takes you to be: a member's GitHub login, or the operator's token",
        inputs: &[],
    },
    Operation {
        id: "members.add",
        method: Method::Post,
        path: "/v1/members",
        cli: &["members", "add"],
        mcp_tool: "add_member",
        summary: "Add someone to the team by GitHub login: they can sign in, use the API and open previews",
        inputs: &[LOGIN],
    },
    Operation {
        id: "members.list",
        method: Method::Get,
        path: "/v1/members",
        cli: &["members", "list"],
        mcp_tool: "list_members",
        summary: "List the team's members",
        inputs: &[],
    },
    Operation {
        id: "members.remove",
        method: Method::Delete,
        path: "/v1/members/{login}",
        cli: &["members", "remove"],
        mcp_tool: "remove_member",
        summary: "Remove someone from the team: their tokens and sessions stop on their next request",
        inputs: &[LOGIN],
    },
    Operation {
        id: "servers.connect",
        method: Method::Post,
        path: "/v1/servers",
        cli: &["servers", "connect"],
        mcp_tool: "connect_server",
        summary: "Connect a server over SSH: Weft makes it a key of its own and says how to add it",
        inputs: &[
            Input { name: "host", summary: "The server's host name or IP address", required: true },
            Input { name: "user", summary: "The user to connect as [default: root]", required: false },
            Input { name: "port", summary: "The SSH port [default: 22]", required: false },
        ],
    },
    Operation {
        id: "servers.install_script",
        method: Method::Get,
        path: "/v1/servers/{id}/install-script",
        cli: &["servers", "install-script"],
        mcp_tool: "get_install_script",
        summary: "The script that installs Weft on a connected server, to run there as root",
        inputs: &[Input {
            name: "id",
            summary: "The server's id, from `weft servers connect`",
            required: true,
        }],
    },
    Operation {
        id: "servers.list",
        method: Method::Get,
        path: "/v1/servers",
        cli: &["servers", "list"],
        mcp_tool: "list_servers",
        summary: "List the servers whose agents have connected, and whether each is online",
        inputs: &[],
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

    #[test]
    fn declares_every_path_placeholder_as_an_input() {
        for op in OPERATIONS {
            let placeholders = op.path.split('{').skip(1).filter_map(|rest| rest.split('}').next());
            for placeholder in placeholders {
                let input = op.inputs.iter().find(|i| i.name == placeholder);
                assert!(
                    input.is_some_and(|i| i.required),
                    "{}: {{{placeholder}}} is not a required input",
                    op.id
                );
            }
            for (i, input) in op.inputs.iter().enumerate() {
                assert!(
                    op.inputs.iter().skip(i + 1).all(|other| other.name != input.name),
                    "{}: {} twice",
                    op.id,
                    input.name
                );
            }
        }
    }
}
