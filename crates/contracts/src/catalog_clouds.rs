//! Cloud accounts' operations (decision 0021), how the autoscaler treats each, and the activity log it writes
//! (decision 0025), and what each server takes (decision 0024), listed in `OPERATIONS`.

use crate::operations::{Guard, Input, Method, Operation};

const PROVIDER: Input =
    Input { name: "provider", summary: "digitalocean, hetzner or vultr", required: true, flag: false };

pub(crate) const CONNECT: Operation = Operation {
    id: "clouds.connect",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/clouds",
    cli: &["clouds", "connect"],
    mcp_tool: "connect_cloud",
    summary: "Connect a DigitalOcean, Hetzner or Vultr account so Weft can create servers in it",
    inputs: &[
        PROVIDER,
        Input {
            name: "region",
            summary: "Where to create servers, as the provider names it (fra1, nbg1, ams)",
            required: true,
            flag: false,
        },
        Input {
            name: "max_servers",
            summary: "The most servers Weft may run in the account",
            required: true,
            flag: false,
        },
        Input {
            name: "token",
            summary: "An API token for the account, allowed to create and delete servers",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const LIST: Operation = Operation {
    id: "clouds.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/clouds",
    cli: &["clouds", "list"],
    mcp_tool: "list_clouds",
    summary: "List the connected cloud accounts and the servers Weft made in each",
    inputs: &[],
};

pub(crate) const DISCONNECT: Operation = Operation {
    id: "clouds.disconnect",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/clouds/{provider}",
    cli: &["clouds", "disconnect"],
    mcp_tool: "disconnect_cloud",
    summary: "Forget a cloud account's token, once Weft runs no servers in it",
    inputs: &[PROVIDER],
};

pub(crate) const SCALING: Operation = Operation {
    id: "clouds.scaling",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/clouds/{provider}/scaling",
    cli: &["clouds", "scaling"],
    mcp_tool: "set_cloud_scaling",
    summary: "Set how the autoscaler treats a cloud account: on, dry-run (only says what it would do) or off",
    inputs: &[PROVIDER, Input { name: "mode", summary: "on, dry-run or off", required: true, flag: false }],
};

pub(crate) const LIMIT: Operation = Operation {
    id: "clouds.limit",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/clouds/{provider}/limit",
    cli: &["clouds", "limit"],
    mcp_tool: "set_cloud_limit",
    summary: "Set the most servers Weft may run in a connected cloud account, never below those it runs there, and \
              say what that costs a month at most",
    inputs: &[
        PROVIDER,
        Input {
            name: "max_servers",
            summary: "The most servers Weft may run in the account",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const ACTIVITY: Operation = Operation {
    id: "activity.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/activity",
    cli: &["activity"],
    mcp_tool: "list_activity",
    summary: "Who changed what, newest first: every change people made, and every autoscaling action and why",
    inputs: &[],
};

pub(crate) const LABEL_SERVER: Operation = Operation {
    id: "servers.label",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/servers/{id}/labels",
    cli: &["servers", "label"],
    mcp_tool: "label_server",
    summary: "Set what a server takes: production apps (prod), previews (preview) and builds (build), or some of them; with a bucket, builds go to the servers labelled build",
    inputs: &[
        Input {
            name: "id",
            summary: "The server's id, from `weft servers list`",
            required: true,
            flag: false,
        },
        Input {
            name: "labels",
            summary: "prod, preview or build, comma separated",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const CREATE_SERVER: Operation = Operation {
    id: "servers.create",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/clouds/{provider}/servers",
    cli: &["servers", "create"],
    mcp_tool: "create_server",
    summary: "Create a server in a connected cloud account; it installs Weft on its first boot",
    inputs: &[PROVIDER],
};

pub(crate) const DESTROY_SERVER: Operation = Operation {
    id: "servers.destroy",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/servers/{id}",
    cli: &["servers", "destroy"],
    mcp_tool: "destroy_server",
    summary: "Destroy a server Weft created in a cloud account",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};
