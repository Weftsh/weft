//! The access policy's operations (decision 0019), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

const WHO: Input = Input {
    name: "who",
    summary: "team-members, org:<org>, team:<org>/<team>, user:<login> (as GitHub names them) or share-links",
    required: true,
    flag: false,
};

pub(crate) const SHOW: Operation = Operation {
    id: "access.show",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/access",
    cli: &["access", "show"],
    mcp_tool: "get_access",
    title: "Show who can open a project",
    effect: Effect::READS,
    summary: "Who may open a project's previews, and whether production asks for sign-in too",
    inputs: &[PROJECT],
};

pub(crate) const ALLOW: Operation = Operation {
    id: "access.allow",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/access/allow",
    cli: &["access", "allow"],
    mcp_tool: "allow_access",
    title: "Let someone open previews",
    effect: Effect::OPENS,
    summary: "Let someone into a project's previews: its team members, a GitHub org, team or user",
    inputs: &[PROJECT, WHO],
};

pub(crate) const DENY: Operation = Operation {
    id: "access.deny",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/access/deny",
    cli: &["access", "deny"],
    mcp_tool: "deny_access",
    title: "Stop letting someone open previews",
    effect: Effect::OVERWRITES,
    summary: "Stop letting someone into a project's previews; whoever is signed in is checked on their next request",
    inputs: &[PROJECT, WHO],
};

pub(crate) const PROTECT_PRODUCTION: Operation = Operation {
    id: "access.protect_production",
    guard: Guard::Production,
    method: Method::Put,
    path: "/v1/projects/{name}/access/production",
    cli: &["access", "protect-production"],
    mcp_tool: "protect_production",
    title: "Turn sign-in on production on or off",
    effect: Effect::OVERWRITES,
    summary: "Ask for sign-in on production too (on), or leave production public (off)",
    inputs: &[PROJECT, Input { name: "protect", summary: "on or off", required: true, flag: false }],
};

pub(crate) const PRIVATE: Operation = Operation {
    id: "access.private",
    guard: Guard::Production,
    method: Method::Put,
    path: "/v1/projects/{name}/access/private",
    cli: &["access", "private"],
    mcp_tool: "make_private",
    title: "Make a project private or public",
    effect: Effect::OVERWRITES,
    summary: "Give a project no public address (on): no visitor reaches it, only the projects in a private network \
              with it, at http://<project>.internal; or give it its address back (off)",
    inputs: &[PROJECT, Input { name: "private", summary: "on or off", required: true, flag: false }],
};

pub(crate) const SHARE: Operation = Operation {
    id: "share.create",
    guard: Guard::Production,
    method: Method::Post,
    path: "/v1/projects/{name}/share",
    cli: &["share"],
    mcp_tool: "create_share_link",
    title: "Create a preview share link",
    effect: Effect::OPENS.every_time(),
    summary: "A link that opens a branch's preview for someone without GitHub, until it runs out",
    inputs: &[
        PROJECT,
        Input {
            name: "branch",
            summary: "The branch whose preview it opens [default: the project's production branch]",
            required: false,
            flag: false,
        },
        Input {
            name: "days",
            summary: "How many days it lasts, up to 30 [default: 7]",
            required: false,
            flag: false,
        },
    ],
};

const LINK: Input = Input {
    name: "id",
    summary: "The link's id (shl_…), from `weft share-links list` or what `weft share` printed",
    required: true,
    flag: false,
};

pub(crate) const SHARE_LINKS_LIST: Operation = Operation {
    id: "share_links.list",
    guard: Guard::Read,
    method: Method::Get,
    path: "/v1/projects/{name}/share-links",
    cli: &["share-links", "list"],
    mcp_tool: "list_share_links",
    title: "List preview share links",
    effect: Effect::READS,
    summary: "List a project's share links that have not run out: the branch, who made each and until when, and who \
              revoked one (never the links themselves)",
    inputs: &[PROJECT],
};

pub(crate) const SHARE_LINKS_REVOKE: Operation = Operation {
    id: "share_links.revoke",
    guard: Guard::Production,
    method: Method::Delete,
    path: "/v1/projects/{name}/share-links/{id}",
    cli: &["share-links", "revoke"],
    mcp_tool: "revoke_share_link",
    title: "Revoke a preview share link",
    effect: Effect::OVERWRITES,
    summary: "Stop one share link, in browsers that already opened it too; the project's other links go on working. \
              Routers refuse it from their next refresh",
    inputs: &[PROJECT, LINK],
};
