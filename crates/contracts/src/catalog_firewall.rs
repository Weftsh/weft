//! A project's firewall's operations (decision 0056), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

const RANGE: Input = Input {
    name: "range",
    summary: "An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32)",
    required: true,
    flag: false,
};

pub(crate) const SHOW: Operation = Operation {
    id: "firewall.show",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/firewall",
    cli: &["firewall", "show"],
    mcp_tool: "get_firewall",
    title: "Show a project's firewall",
    effect: Effect::READS,
    summary: "The addresses a project refuses or lets in alone, and how many requests each address may send",
    inputs: &[PROJECT],
};

pub(crate) const BLOCK: Operation = Operation {
    id: "firewall.block",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/firewall/block",
    cli: &["firewall", "block"],
    mcp_tool: "block_addresses",
    title: "Block an IP address or range",
    effect: Effect::OVERWRITES,
    summary: "Refuse an address or a range on every one of a project's addresses, whatever lets it in",
    inputs: &[PROJECT, RANGE],
};

pub(crate) const ALLOW: Operation = Operation {
    id: "firewall.allow",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/firewall/allow",
    cli: &["firewall", "allow"],
    mcp_tool: "allow_addresses",
    title: "Allow an IP address or range",
    effect: Effect::OVERWRITES,
    summary: "Let an address or a range in; once any is let in, every address no allow rule covers is refused",
    inputs: &[PROJECT, RANGE],
};

pub(crate) const REMOVE: Operation = Operation {
    id: "firewall.remove",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/firewall/remove",
    cli: &["firewall", "remove"],
    mcp_tool: "remove_firewall_rule",
    title: "Remove a firewall rule",
    effect: Effect::OVERWRITES,
    summary: "Take away the rule for an address or a range, block or allow",
    inputs: &[PROJECT, RANGE],
};

pub(crate) const LIMIT: Operation = Operation {
    id: "firewall.limit",
    guard: Guard::Production,
    method: Method::Put,
    path: "/v1/projects/{name}/firewall/limit",
    cli: &["firewall", "limit"],
    mcp_tool: "set_rate_limit",
    title: "Set a rate limit",
    effect: Effect::OVERWRITES,
    summary: "Hold each address to a number of requests in a window, all at once if they come at once, or off",
    inputs: &[
        PROJECT,
        Input {
            name: "requests",
            summary: "How many requests each address may send in the window (1 to 1000000), or off",
            required: true,
            flag: false,
        },
        Input {
            name: "per",
            summary: "The window, in seconds, 1 to 86400 [default: 60]",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const CLOUDFLARE: Operation = Operation {
    id: "firewall.cloudflare",
    guard: Guard::Production,
    method: Method::Put,
    path: "/v1/projects/{name}/firewall/cloudflare",
    cli: &["firewall", "cloudflare"],
    mcp_tool: "set_cloudflare_in_front",
    title: "Turn Cloudflare in front on or off",
    effect: Effect::OVERWRITES,
    summary: "Put Cloudflare in front of a project's custom domains (served to Cloudflare alone, which is believed \
              about who each visitor is), or take it away",
    inputs: &[PROJECT, Input { name: "state", summary: "on or off", required: true, flag: false }],
};
