//! Servers connected over SSH and the install that makes them Weft servers (decision 0016), the list of servers
//! whose agents have called in, removing one (decision 0063), draining one (decision 0071), and rotating or
//! revoking the SSH key Weft holds for one (decision 0070), and diagnosing one for support (decision 0081), listed in
//! `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const CONNECT: Operation = Operation {
    id: "servers.connect",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers",
    cli: &["servers", "connect"],
    mcp_tool: "connect_server",
    title: "Connect a server over SSH",
    effect: Effect::OPENS.every_time().outside(),
    summary: "Connect a server over SSH: Weft makes it a key of its own and says how to add it",
    inputs: &[
        Input { name: "host", summary: "The server's host name or IP address", required: true, flag: false },
        Input {
            name: "user",
            summary: "The user to connect as [default: root]",
            required: false,
            flag: false,
        },
        Input { name: "port", summary: "The SSH port [default: 22]", required: false, flag: false },
        Input {
            name: "keep_key",
            summary: "Weft keeps its SSH key to the server. Left out or false, Weft takes the key off again once the \
                      server's agent has called in after the install",
            required: false,
            flag: true,
        },
    ],
};

pub(crate) const INSTALL_SCRIPT: Operation = Operation {
    id: "servers.install_script",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/servers/{id}/install-script",
    cli: &["servers", "install-script"],
    mcp_tool: "get_install_script",
    title: "Get a server's install script",
    effect: Effect::HANDS_OUT,
    summary: "The script that installs Weft on a connected server, to run there as root",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers connect`",
        required: true,
        flag: false,
    }],
};

pub(crate) const INSTALL: Operation = Operation {
    id: "servers.install",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers/{id}/install",
    cli: &["servers", "install"],
    mcp_tool: "install_server",
    title: "Install Weft on a server",
    effect: Effect::ADDS.every_time().outside().strangers(),
    summary: "Install Weft on a connected server over SSH: check it first, then install the agent and router",
    inputs: &[
        Input {
            name: "id",
            summary: "The server's id, from `weft servers connect`",
            required: true,
            flag: false,
        },
        Input {
            name: "password",
            summary: "A one-time password for the user Weft connects as, to add Weft's key with and never kept: \
                      `--password` reads it from WEFT_SSH_PASSWORD or one piped line, never an argument",
            required: false,
            flag: false,
        },
        Input {
            name: "keep_key",
            summary: "Weft keeps its SSH key to the server from now on. Left out or false, the choice made earlier \
                      stands: `weft servers revoke-key` is the way to give a kept key up",
            required: false,
            flag: true,
        },
    ],
};

pub(crate) const LIST: Operation = Operation {
    id: "servers.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/servers",
    cli: &["servers", "list"],
    mcp_tool: "list_servers",
    title: "List servers",
    effect: Effect::READS,
    summary: "List the servers whose agents have connected, and whether each is online",
    inputs: &[],
};

pub(crate) const DIAGNOSE: Operation = Operation {
    id: "servers.diagnose",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/servers/{id}/diagnose",
    cli: &["servers", "diagnose"],
    mcp_tool: "diagnose_server",
    title: "Diagnose a server",
    effect: Effect::READS,
    summary: "Bundle what Weft knows of a server for support: its agent's health, the apps on it and what is moving, \
              where the team's builds are kept, and the recent activity that names it; nothing secret",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};

pub(crate) const REMOVE: Operation = Operation {
    id: "servers.remove",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers/{id}/remove",
    cli: &["servers", "remove"],
    mcp_tool: "remove_server",
    title: "Remove a server",
    effect: Effect::OVERWRITES.outside(),
    summary: "Remove a server Weft did not make: refused while apps run on it or a marketplace service is on it; Weft \
              takes itself off it over SSH, forgets its key and answers its agent no more",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};

pub(crate) const DRAIN: Operation = Operation {
    id: "servers.drain",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers/{id}/drain",
    cli: &["servers", "drain"],
    mcp_tool: "drain_server",
    title: "Drain a server",
    effect: Effect::OVERWRITES.outside(),
    summary: "Drain a server: it takes no new apps, and its apps move to the team's other servers one at a time, \
              with no request failing; the marketplace services on it stay there and go on running; refused when an \
              app was deployed from a folder and the team's bucket does not hold its build, when its next app fits on \
              no other server, or when one is moving onto it",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};

pub(crate) const UNDRAIN: Operation = Operation {
    id: "servers.undrain",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers/{id}/undrain",
    cli: &["servers", "undrain"],
    mcp_tool: "undrain_server",
    title: "Stop draining a server",
    effect: Effect::ADDS.outside(),
    summary: "Stop draining a server: it takes apps again; the move under way off it goes on to its end, nothing more \
              moves off it, and the apps already moved stay moved",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};

pub(crate) const ROTATE_KEY: Operation = Operation {
    id: "servers.rotate_key",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers/{id}/rotate-key",
    cli: &["servers", "rotate-key"],
    mcp_tool: "rotate_server_key",
    title: "Rotate a server's SSH key",
    effect: Effect::OVERWRITES.every_time().outside(),
    summary: "Replace the SSH key Weft holds for a server: the new one goes on and is checked before the old one \
              comes off, so Weft is never locked out; after a revoke, says how to add the new one by hand",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};

pub(crate) const REVOKE_KEY: Operation = Operation {
    id: "servers.revoke_key",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/servers/{id}/revoke-key",
    cli: &["servers", "revoke-key"],
    mcp_tool: "revoke_server_key",
    title: "Revoke a server's SSH key",
    effect: Effect::OVERWRITES.outside(),
    summary: "Forget the SSH key Weft holds for a server and take it off the server; its agent carries on over its \
              own connection, and a server Weft cannot reach has the key forgotten all the same",
    inputs: &[Input {
        name: "id",
        summary: "The server's id, from `weft servers list`",
        required: true,
        flag: false,
    }],
};
