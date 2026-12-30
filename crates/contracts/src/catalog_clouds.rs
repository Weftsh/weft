//! Cloud accounts' operations (decision 0021), how the autoscaler treats each, and the activity log it writes
//! (decision 0025), and what each server takes (decision 0024), listed in `OPERATIONS`.

use crate::effect::Effect;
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
    title: "Connect a cloud account",
    effect: Effect::OVERWRITES.outside(),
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
        Input {
            name: "size",
            summary: "The size of the servers Weft makes there, as the provider names it [default: 2 vCPUs and about 4 GB]",
            required: false,
            flag: false,
        },
        Input {
            name: "leave_servers",
            summary: "Connect again with a token that does not see the servers Weft made: they are gone, or yours to remove at the provider",
            required: false,
            flag: true,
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
    title: "List cloud accounts",
    effect: Effect::READS,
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
    title: "Disconnect a cloud account",
    effect: Effect::OVERWRITES.outside(),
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
    title: "Set autoscaling for a cloud account",
    effect: Effect::OVERWRITES.outside(),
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
    title: "Set a cloud account's server limit",
    effect: Effect::OVERWRITES.outside(),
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
    title: "Show the activity log",
    effect: Effect::READS,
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
    title: "Set what a server runs",
    effect: Effect::OVERWRITES.outside(),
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

pub(crate) const WEFT_LOGS: Operation = Operation {
    id: "servers.weft_logs",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/servers/{id}/weft-logs",
    cli: &["servers", "weft-logs"],
    mcp_tool: "send_weft_logs",
    title: "Turn sending of Weft's own logs on or off",
    effect: Effect::OVERWRITES.outside(),
    summary: "Send the log lines of Weft's own agent and router on a server to the PostHog project of whoever runs \
              this control plane (on), or stop (off): never the logs of its apps. Every server is off until this turns \
              it on",
    inputs: &[
        Input {
            name: "id",
            summary: "The server's id, from `weft servers list`",
            required: true,
            flag: false,
        },
        Input { name: "weft_logs", summary: "on or off", required: true, flag: false },
    ],
};

pub(crate) const CREATE_SERVER: Operation = Operation {
    id: "servers.create",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/clouds/{provider}/servers",
    cli: &["servers", "create"],
    mcp_tool: "create_server",
    title: "Create a cloud server",
    effect: Effect::ADDS.every_time().outside(),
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
    title: "Destroy a cloud server",
    effect: Effect::OVERWRITES.outside(),
    summary: "Destroy a server Weft created in a cloud account: refused while apps run on it or a marketplace service is \
              on it",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};

pub(crate) const SIZE: Operation = Operation {
    id: "clouds.size",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/clouds/{provider}/size",
    cli: &["clouds", "size"],
    mcp_tool: "set_cloud_size",
    title: "Set the size of new cloud servers",
    effect: Effect::OVERWRITES.outside(),
    summary: "Set the size of the servers Weft makes in a connected cloud account from now on, as the provider names it; empty goes back to the size Weft picks",
    inputs: &[
        PROVIDER,
        Input {
            name: "size",
            summary: "The size, as the provider names it (s-4vcpu-8gb, cx32, vc2-4c-8gb); empty for the size Weft picks",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const SIZES: Operation = Operation {
    id: "clouds.sizes",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/clouds/{provider}/sizes",
    cli: &["clouds", "sizes"],
    mcp_tool: "list_cloud_sizes",
    title: "List a cloud account's server sizes",
    effect: Effect::READS.outside(),
    summary: "List the sizes a connected cloud account's provider offers in its region, with vCPUs, memory, disk and monthly price",
    inputs: &[PROVIDER],
};

pub(crate) const SIZES_FOR_TOKEN: Operation = Operation {
    id: "clouds.sizes_for_token",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/clouds/sizes",
    cli: &["clouds", "sizes-for"],
    mcp_tool: "list_cloud_sizes_for_token",
    title: "List server sizes before connecting a cloud",
    effect: Effect::READS.outside(),
    summary: "List the sizes a provider offers in a region, with a token for the account, before it is connected; the token is used for this call alone",
    inputs: &[
        PROVIDER,
        Input {
            name: "region",
            summary: "Where to create servers, as the provider names it (fra1, nbg1, ams)",
            required: true,
            flag: false,
        },
        Input {
            name: "token",
            summary: "An API token for the account, used for this call alone and never kept",
            required: true,
            flag: false,
        },
    ],
};
