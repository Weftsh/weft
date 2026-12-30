# Weft reference: every command and MCP tool

Generated from the contract by `weft reference`; do not edit. Every operation is one HTTP route, one `weft` command and one MCP tool (`weft mcp`), so what one can do, the others can. Add `--json` to any command for machine-readable output. Exit codes: 0 done, 2 the command was mistyped, 3 an input was refused, 4 the token was refused or does not reach this, 5 no such thing, 6 it conflicts with what is there, 7 the control plane is unreachable, 8 it needs the team's plan (`weft billing checkout`). A write may carry an idempotency key (`--idempotency-key`, MCP `idempotency_key`, header `Idempotency-Key`): sent again, it happens once.

## `weft abuse`

Show the reports of abuse waiting to be read, of every team, and the projects taken down, with why.

- HTTP: `GET /v1/abuse`
- MCP tool: `list_abuse`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

## `weft abuse takedown`

Take a project down: its names leave DNS and its servers stop serving and running it within a minute, deploys are refused, its open reports close, and its team is shown why.

- HTTP: `POST /v1/abuse/takedowns/{project}`
- MCP tool: `take_down_project`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

| Input | | What it is |
| --- | --- | --- |
| `project` | required | The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team alone has it |
| `reason` | required | Why, in words its team is shown: "Phishing for a bank's customers" |

## `weft abuse restore`

Put a project taken down back: its names and routes return, and the reputation check leaves it alone from then.

- HTTP: `DELETE /v1/abuse/takedowns/{project}`
- MCP tool: `restore_project`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

| Input | | What it is |
| --- | --- | --- |
| `project` | required | The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team alone has it |

## `weft abuse dismiss`

Close a report of abuse with nothing done: the app was not what it said.

- HTTP: `POST /v1/abuse/reports/{report}/dismiss`
- MCP tool: `dismiss_report`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

| Input | | What it is |
| --- | --- | --- |
| `report` | required | The report's id, from `weft abuse` |

## `weft access show`

Who may open a project's previews, and whether production asks for sign-in too.

- HTTP: `GET /v1/projects/{name}/access`
- MCP tool: `get_access`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft access allow`

Let someone into a project's previews: its team members, a GitHub org, team or user.

- HTTP: `POST /v1/projects/{name}/access/allow`
- MCP tool: `allow_access`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `who` | required | team-members, org:<org>, team:<org>/<team>, user:<login> (as GitHub names them) or share-links |

## `weft access deny`

Stop letting someone into a project's previews; whoever is signed in is checked on their next request.

- HTTP: `POST /v1/projects/{name}/access/deny`
- MCP tool: `deny_access`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `who` | required | team-members, org:<org>, team:<org>/<team>, user:<login> (as GitHub names them) or share-links |

## `weft access protect-production`

Ask for sign-in on production too (on), or leave production public (off).

- HTTP: `PUT /v1/projects/{name}/access/production`
- MCP tool: `protect_production`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `protect` | required | on or off |

## `weft access private`

Give a project no public address (on): no visitor reaches it, only the projects in a private network with it, at http://<project>.internal; or give it its address back (off).

- HTTP: `PUT /v1/projects/{name}/access/private`
- MCP tool: `make_private`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `private` | required | on or off |

## `weft share`

A link that opens a branch's preview for someone without GitHub, until it runs out.

- HTTP: `POST /v1/projects/{name}/share`
- MCP tool: `create_share_link`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `branch` | optional | The branch whose preview it opens [default: the project's production branch] |
| `days` | optional | How many days it lasts, up to 30 [default: 7] |

## `weft share-links list`

List a project's share links that have not run out: the branch, who made each and until when, and who revoked one (never the links themselves).

- HTTP: `GET /v1/projects/{name}/share-links`
- MCP tool: `list_share_links`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft share-links revoke`

Stop one share link, in browsers that already opened it too; the project's other links go on working. Routers refuse it from their next refresh.

- HTTP: `DELETE /v1/projects/{name}/share-links/{id}`
- MCP tool: `revoke_share_link`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `id` | required | The link's id (shl_…), from `weft share-links list` or what `weft share` printed |

## `weft agents rollout`

Show the agent release servers are moving to: its stage, each server that took it and how it went, and the servers that must be installed again to move.

- HTTP: `GET /v1/agents/rollout`
- MCP tool: `agent_rollout`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

## `weft agents halt`

The kill switch: no server takes the agent release from now on, and those that did go back to the version they ran before.

- HTTP: `POST /v1/agents/rollout/halt`
- MCP tool: `halt_agent_rollout`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

## `weft secret-key status`

Show where a change of the control plane's secret key stands: the keys it holds, and the values, servers and deployments still under the key before, until it may be removed.

- HTTP: `GET /v1/secret-key`
- MCP tool: `secret_key_status`
- Token: the operator's own, the control plane's `WEFT_TOKEN`; never a person's or an agent's

## `weft blobs put`

A URL to PUT a file to, in the team's own bucket, for 15 minutes: the file goes straight there, never through Weft, and replaces any file at that path.

- HTTP: `POST /v1/projects/{name}/blobs`
- MCP tool: `upload_blob`
- Token: one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `path` | required | Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, such as avatars/ada.png |

## `weft blobs url`

A URL anyone holding it can GET a file from, straight from the team's own bucket, until it expires.

- HTTP: `GET /v1/projects/{name}/blobs/url`
- MCP tool: `blob_url`
- Token: one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `path` | required | Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, such as avatars/ada.png |
| `expires` | optional | Seconds the URL lasts, 1 to 604800 (7 days) [default: 3600] |

## `weft blobs list`

A project's files, by path, with their sizes and when each was written: the first thousand.

- HTTP: `GET /v1/projects/{name}/blobs`
- MCP tool: `list_blobs`
- Token: one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `prefix` | optional | List only the paths that start with this, such as avatars/ [default: every path] |

## `weft blobs rm`

Remove a file from the project's blobs; removing one that is not there is done too.

- HTTP: `DELETE /v1/projects/{name}/blobs`
- MCP tool: `delete_blob`
- Token: one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `path` | required | Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, such as avatars/ada.png |

## `weft uploads create`

Where to PUT a folder's packed archive (a gzipped tar of it under build/) to deploy it, for 15 minutes: the team's own bucket, by a signed URL, or the control plane when the team has none. `weft deploy --folder` packs, sends and deploys in one command.

- HTTP: `POST /v1/projects/{name}/uploads`
- MCP tool: `create_upload`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `bytes` | required | The archive's size in bytes, at most 104857600 (100 MB) |
| `sha256` | required | The archive's SHA-256, as 64 lowercase hex digits |

## `weft clouds connect`

Connect a DigitalOcean, Hetzner or Vultr account so Weft can create servers in it.

- HTTP: `POST /v1/clouds`
- MCP tool: `connect_cloud`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |
| `region` | required | Where to create servers, as the provider names it (fra1, nbg1, ams) |
| `max_servers` | required | The most servers Weft may run in the account |
| `token` | required | An API token for the account, allowed to create and delete servers |
| `size` | optional | The size of the servers Weft makes there, as the provider names it [default: 2 vCPUs and about 4 GB] |
| `leave_servers` | flag | Connect again with a token that does not see the servers Weft made: they are gone, or yours to remove at the provider |

## `weft clouds list`

List the connected cloud accounts and the servers Weft made in each.

- HTTP: `GET /v1/clouds`
- MCP tool: `list_clouds`
- Token: a person's or the operator's; never an agent token

## `weft clouds disconnect`

Forget a cloud account's token, once Weft runs no servers in it.

- HTTP: `DELETE /v1/clouds/{provider}`
- MCP tool: `disconnect_cloud`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |

## `weft clouds scaling`

Set how the autoscaler treats a cloud account: on, dry-run (only says what it would do) or off.

- HTTP: `PUT /v1/clouds/{provider}/scaling`
- MCP tool: `set_cloud_scaling`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |
| `mode` | required | on, dry-run or off |

## `weft clouds limit`

Set the most servers Weft may run in a connected cloud account, never below those it runs there, and say what that costs a month at most.

- HTTP: `PUT /v1/clouds/{provider}/limit`
- MCP tool: `set_cloud_limit`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |
| `max_servers` | required | The most servers Weft may run in the account |

## `weft clouds size`

Set the size of the servers Weft makes in a connected cloud account from now on, as the provider names it; empty goes back to the size Weft picks.

- HTTP: `PUT /v1/clouds/{provider}/size`
- MCP tool: `set_cloud_size`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |
| `size` | required | The size, as the provider names it (s-4vcpu-8gb, cx32, vc2-4c-8gb); empty for the size Weft picks |

## `weft clouds sizes`

List the sizes a connected cloud account's provider offers in its region, with vCPUs, memory, disk and monthly price.

- HTTP: `GET /v1/clouds/{provider}/sizes`
- MCP tool: `list_cloud_sizes`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |

## `weft clouds sizes-for`

List the sizes a provider offers in a region, with a token for the account, before it is connected; the token is used for this call alone.

- HTTP: `POST /v1/clouds/sizes`
- MCP tool: `list_cloud_sizes_for_token`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |
| `region` | required | Where to create servers, as the provider names it (fra1, nbg1, ams) |
| `token` | required | An API token for the account, used for this call alone and never kept |

## `weft activity`

Who changed what, newest first: every change people made, and every autoscaling action and why.

- HTTP: `GET /v1/activity`
- MCP tool: `list_activity`
- Token: a person's or the operator's; never an agent token

## `weft servers label`

Set what a server takes: production apps (prod), previews (preview) and builds (build), or some of them; with a bucket, builds go to the servers labelled build.

- HTTP: `PUT /v1/servers/{id}/labels`
- MCP tool: `label_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |
| `labels` | required | prod, preview or build, comma separated |

## `weft servers weft-logs`

Send the log lines of Weft's own agent and router on a server to the PostHog project of whoever runs this control plane (on), or stop (off): never the logs of its apps. Every server is off until this turns it on.

- HTTP: `PUT /v1/servers/{id}/weft-logs`
- MCP tool: `send_weft_logs`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |
| `weft_logs` | required | on or off |

## `weft servers create`

Create a server in a connected cloud account; it installs Weft on its first boot.

- HTTP: `POST /v1/clouds/{provider}/servers`
- MCP tool: `create_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `provider` | required | digitalocean, hetzner or vultr |

## `weft servers destroy`

Destroy a server Weft created in a cloud account: refused while apps run on it or a marketplace service is on it.

- HTTP: `DELETE /v1/servers/{id}`
- MCP tool: `destroy_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft billing`

Show the team's plan: whether this control plane bills, where the plan stands, the servers it counts, what a month costs, and whether the team may deploy now.

- HTTP: `GET /v1/billing`
- MCP tool: `show_billing`
- Token: a person's or the operator's; never an agent token

## `weft billing checkout`

Get a Stripe Checkout link to pay for the plan at: $5 a month with 2 servers, $3 for each after, prorated. Asked again, the same link; with a promotion code, a new one, and the link before closes.

- HTTP: `POST /v1/billing/checkout`
- MCP tool: `start_checkout`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `promo_code` | optional | Optional Stripe promotion code; only a 100% off forever code skips collecting a card |

## `weft billing portal`

Get a link to Stripe's billing portal, where the card is changed, invoices read and the plan cancelled.

- HTTP: `POST /v1/billing/portal`
- MCP tool: `open_billing_portal`
- Token: a person's or the operator's; never an agent token

## `weft referrals`

Show this member's referral link, how many people signed up with it, how many converted to a paid plan, and how many free months they have earned.

- HTTP: `GET /v1/referrals`
- MCP tool: `show_referrals`
- Token: a person's or the operator's; never an agent token

## `weft referrals copied`

Record that this member copied their referral link (analytics).

- HTTP: `POST /v1/referrals/copied`
- MCP tool: `copied_referral_link`
- Token: a person's or the operator's; never an agent token

## `weft edge`

Show edge mode: the one address every app of the team answers at, and the servers that hold it.

- HTTP: `GET /v1/edge`
- MCP tool: `show_edge`
- Token: a person's or the operator's; never an agent token

## `weft edge enable`

Turn edge mode on: one permanent address every app answers at, held by an online production server in the cloud account with automatic failover standby once a second joins.

- HTTP: `POST /v1/edge`
- MCP tool: `enable_edge`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `cloud` | required | The connected account whose servers hold it: digitalocean, hetzner or vultr |

## `weft edge disable`

Turn edge mode off: every app answers at its own server's address again, and the address is given back two minutes after Weft's names have left it, for the provider to give to another customer. Answers each custom domain whose A record may still be the address, with the record to make in its place.

- HTTP: `DELETE /v1/edge`
- MCP tool: `disable_edge`
- Token: a person's or the operator's; never an agent token

## `weft firewall show`

The addresses a project refuses or lets in alone, and how many requests each address may send.

- HTTP: `GET /v1/projects/{name}/firewall`
- MCP tool: `get_firewall`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft firewall block`

Refuse an address or a range on every one of a project's addresses, whatever lets it in.

- HTTP: `POST /v1/projects/{name}/firewall/block`
- MCP tool: `block_addresses`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `range` | required | An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32) |

## `weft firewall allow`

Let an address or a range in; once any is let in, every address no allow rule covers is refused.

- HTTP: `POST /v1/projects/{name}/firewall/allow`
- MCP tool: `allow_addresses`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `range` | required | An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32) |

## `weft firewall remove`

Take away the rule for an address or a range, block or allow.

- HTTP: `POST /v1/projects/{name}/firewall/remove`
- MCP tool: `remove_firewall_rule`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `range` | required | An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32) |

## `weft firewall limit`

Hold each address to a number of requests in a window, all at once if they come at once, or off.

- HTTP: `PUT /v1/projects/{name}/firewall/limit`
- MCP tool: `set_rate_limit`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `requests` | required | How many requests each address may send in the window (1 to 1000000), or off |
| `per` | optional | The window, in seconds, 1 to 86400 [default: 60] |

## `weft firewall cloudflare`

Put Cloudflare in front of a project's custom domains (served to Cloudflare alone, which is believed about who each visitor is), or take it away.

- HTTP: `PUT /v1/projects/{name}/firewall/cloudflare`
- MCP tool: `set_cloudflare_in_front`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `state` | required | on or off |

## `weft marketplace catalog`

Browse curated marketplace templates (Available and Coming Soon).

- HTTP: `GET /v1/marketplace/catalog`
- MCP tool: `list_marketplace_catalog`
- Token: a person's or the operator's; never an agent token

## `weft marketplace list`

List the team's provisioned marketplace services.

- HTTP: `GET /v1/marketplace/services`
- MCP tool: `list_marketplace_services`
- Token: a person's or the operator's; never an agent token

## `weft marketplace show`

Show one marketplace service, its links, and whether BYO-S3 backup is configured.

- HTTP: `GET /v1/marketplace/services/{service}`
- MCP tool: `get_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |

## `weft marketplace provision`

Provision an Available marketplace template on the team. Its data is on one server alone: if that server is lost, only its backups remain (Coming soon: nothing can be provisioned yet).

- HTTP: `POST /v1/marketplace/services`
- MCP tool: `provision_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `template` | required | Catalog id of a template the catalog lists as available |
| `name` | required | Lowercase letters, digits and hyphens, up to 30 |
| `server` | optional | The id of the server to put it on; left out, the one with the most free memory that can run it |

## `weft marketplace delete`

Delete a marketplace service once one last backup of it is complete, and not at all if that fails; what apps write while it is made may not be in it. Its backups stay, and another service of its template can be restored from them.

- HTTP: `DELETE /v1/marketplace/services/{service}`
- MCP tool: `delete_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |
| `without_backup` | flag | Delete it without a last backup: what was written since its newest complete one is lost |
| `dry_run` | flag | Say what would happen, and change nothing |
| `no_redeploy` | flag | Change the variable only: what runs keeps its values until its next deploy |

## `weft marketplace link`

Link a service to a project and auto-wire its exported env vars (e.g. DATABASE_URL), never in place of one the project has (Coming soon: nothing can be provisioned yet).

- HTTP: `PUT /v1/marketplace/services/{service}/links/{project}`
- MCP tool: `link_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |
| `project` | required | A project's name |
| `environment` | optional | production, preview, or both (default production: a preview would share its data) |
| `dry_run` | flag | Say what would happen, and change nothing |
| `no_redeploy` | flag | Change the variable only: what runs keeps its values until its next deploy |

## `weft marketplace unlink`

Unlink a project and remove the env vars this service injected.

- HTTP: `DELETE /v1/marketplace/services/{service}/links/{project}`
- MCP tool: `unlink_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |
| `project` | required | A project's name |
| `environment` | optional | production, preview, or both (default wherever it is linked) |
| `dry_run` | flag | Say what would happen, and change nothing |
| `no_redeploy` | flag | Change the variable only: what runs keeps its values until its next deploy |

## `weft marketplace backup-config`

Say where a stateful marketplace service is backed up to: the team's own bucket, or another with its key (Coming soon: nothing can be provisioned yet).

- HTTP: `PUT /v1/marketplace/services/{service}/backup`
- MCP tool: `configure_marketplace_backup`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |
| `own_bucket` | flag | Use the bucket the team has connected, with its key: whoever can read it can read the backups. Give no endpoint, region, bucket, prefix or key with it |
| `endpoint` | optional | S3 endpoint URL; needed without own_bucket, as are region, bucket, access_key and secret |
| `region` | optional | S3 region |
| `bucket` | optional | Bucket name |
| `access_key` | optional | Access key id |
| `secret` | optional | Secret access key |
| `prefix` | optional | Optional object prefix |
| `schedule` | optional | Cron for scheduled backups. Left out, a schedule it had is gone and it is backed up only when asked |

## `weft marketplace backup`

Start an on-demand backup to the service's BYO-S3 bucket (Coming soon: nothing can be provisioned yet).

- HTTP: `POST /v1/marketplace/services/{service}/backups`
- MCP tool: `backup_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |

## `weft marketplace backups`

List a marketplace service's backups, and those that deleted services of its template left (newest first).

- HTTP: `GET /v1/marketplace/services/{service}/backups`
- MCP tool: `list_marketplace_backups`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |

## `weft marketplace restore`

Restore a marketplace service from a completed backup in its bucket, in place of what it holds (Coming soon: nothing can be provisioned yet).

- HTTP: `POST /v1/marketplace/services/{service}/restore`
- MCP tool: `restore_marketplace_service`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `service` | required | The marketplace service's name |
| `backup` | required | Backup id (bak_…) |

## `weft networks list`

List the team's private networks and the projects each holds.

- HTTP: `GET /v1/networks`
- MCP tool: `list_networks`
- Token: a person's or the operator's; never an agent token

## `weft networks show`

The projects a private network holds, and what a preview with no partner of its branch reaches.

- HTTP: `GET /v1/networks/{network}`
- MCP tool: `get_network`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `network` | required | The network's name |

## `weft networks create`

Make a private network: the projects it holds reach each other at http://<project>.internal, and no other app reaches them that way.

- HTTP: `POST /v1/networks`
- MCP tool: `create_network`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `name` | required | Lowercase letters, digits and hyphens, up to 30 |

## `weft networks delete`

Delete a private network: its projects no longer reach each other through it.

- HTTP: `DELETE /v1/networks/{network}`
- MCP tool: `delete_network`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `network` | required | The network's name |

## `weft networks add`

Put a project in a private network: it reaches the others there, and they reach it.

- HTTP: `POST /v1/networks/{network}/projects`
- MCP tool: `add_to_network`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `network` | required | The network's name |
| `project` | required | A project's name |

## `weft networks remove`

Take a project out of a private network: it and the others there no longer reach each other.

- HTTP: `DELETE /v1/networks/{network}/projects/{project}`
- MCP tool: `remove_from_network`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `network` | required | The network's name |
| `project` | required | A project's name |

## `weft networks previews-reach-production`

Let a preview whose branch another project lacks call that project's production (on), or refuse it (off).

- HTTP: `PUT /v1/networks/{network}/previews-reach-production`
- MCP tool: `let_previews_reach_production`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `network` | required | The network's name |
| `state` | required | on or off |

## `weft github repos`

The repositories Weft's GitHub App reads for the team, private ones included, and the link to install it on more.

- HTTP: `GET /v1/github/repositories`
- MCP tool: `list_github_repositories`
- Token: a person's or the operator's; never an agent token

## `weft jobs enqueue`

Queue a background job: a payload POSTed to a path of the project's production once it is due, and again after a backoff until the app answers 2xx.

- HTTP: `POST /v1/projects/{name}/jobs`
- MCP tool: `enqueue_job`
- Token: one that reaches the project's production, or its production app's own key (`WEFT_TOKEN`)

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `path` | required | Where in the app it is POSTed, from `/`: /api/email |
| `payload` | optional | The body it is sent with, at most 64 KiB: JSON is sent as application/json [default: none] |
| `delay` | optional | Seconds before its first delivery, at most 2592000 (30 days) [default: 0] |
| `attempts` | optional | How many times at most it is delivered, 1 to 10 [default: 5] |

## `weft jobs list`

A project's latest background jobs: where each stands, its attempts, when it is next due and how its last delivery went (never its payload).

- HTTP: `GET /v1/projects/{name}/jobs`
- MCP tool: `list_jobs`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft app-key show`

How a project's production key (WEFT_TOKEN) stands: when it was last rotated, by whom, and whether production holds the key now in use (never the key itself).

- HTTP: `GET /v1/projects/{name}/app-key`
- MCP tool: `get_app_key`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft app-key rotate`

Rotate a project's production key (WEFT_TOKEN) when it leaked: the old key is refused from this answer on, and production is deployed again so its app is given the new one; jobs already queued are still delivered.

- HTTP: `POST /v1/projects/{name}/app-key/rotate`
- MCP tool: `rotate_app_key`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft storage connect`

Connect the team's own S3-compatible bucket: a write, read and delete test runs first, and a refusal names the permission the key lacks.

- HTTP: `PUT /v1/storage`
- MCP tool: `connect_storage`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `endpoint` | required | The bucket's S3 endpoint, such as https://s3.eu-central-1.amazonaws.com, https://fra1.digitaloceanspaces.com or https://<account>.r2.cloudflarestorage.com |
| `region` | required | The bucket's region, such as eu-central-1, fra1, or auto for R2 |
| `bucket` | required | The bucket's name |
| `prefix` | optional | Where in the bucket Weft keeps its objects: weft unless given; empty for the bucket's root |
| `access_key_id` | required | The access key's id, allowed to write, read, delete and list under the prefix |
| `secret_access_key` | required | The access key's secret (the CLI reads AWS_SECRET_ACCESS_KEY, or asks) |

## `weft storage show`

Show the team's connected bucket, never its secret, and any server it has stopped answering; or say that servers keep everything on disk.

- HTTP: `GET /v1/storage`
- MCP tool: `show_storage`
- Token: a person's or the operator's; never an agent token

## `weft storage disconnect`

Forget the team's bucket: servers keep new objects on disk, and what is in the bucket stays there.

- HTTP: `DELETE /v1/storage`
- MCP tool: `disconnect_storage`
- Token: a person's or the operator's; never an agent token

## `weft storage policy`

The least-privilege policy for the key Weft is given: write, read, delete and list under the prefix, and nothing else; as an IAM policy for AWS S3 and MinIO, and in R2's, Spaces' and B2's words.

- HTTP: `GET /v1/storage/policy`
- MCP tool: `storage_policy`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `bucket` | required | The bucket's name |
| `prefix` | optional | Where in the bucket Weft keeps its objects: weft unless given; empty for the bucket's root |

## `weft projects create`

Create a project that deploys a GitHub repository.

- HTTP: `POST /v1/projects`
- MCP tool: `create_project`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name: lowercase letters, digits, single hyphens |
| `repo` | required | The GitHub repository, as owner/name |
| `root_directory` | optional | Where in the repository the project lives, such as web/site; empty for the repository's root |
| `production_branch` | optional | The branch whose deploys go to production; every other branch deploys a preview [default: the repository's default branch, when Weft's GitHub App reads it, else main] |
| `dockerfile_path` | optional | Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root Dockerfile detection and use native framework detection; "" clears it |
| `node_version` | optional | Node version for builds (20, 22.x, 22.14.0, lts/*); wins over engines.node, .nvmrc and .node-version. Omit or "" / auto for auto-detect (repo pin, else Node 22 LTS) |

## `weft import vercel`

Move a project from Vercel: its repository, root directory, build settings, variables and domains; what cannot carry over is named, and each domain's switch to Weft is walked.

- HTTP: `POST /v1/import/vercel`
- MCP tool: `import_from_vercel`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `vercel_project` | required | The Vercel project's name or id |
| `vercel_token` | required | A Vercel token that can read the project, used for this import and never kept |
| `vercel_team` | optional | The Vercel team the project is under, if any |
| `name` | optional | The Weft project to make or add to [default: Vercel's name] |

## `weft projects list`

List the team's projects.

- HTTP: `GET /v1/projects`
- MCP tool: `list_projects`
- Token: a person's or the operator's; never an agent token

## `weft projects get`

Show one project and its URL.

- HTTP: `GET /v1/projects/{name}`
- MCP tool: `get_project`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft projects update`

Change a project's settings: where it lives, its production branch, its memory and its build settings apply from its next deploy, when it freezes at once, whether auto-deploy and branch previews run, whether a Dockerfile runs as a worker only, and uptime alert prefs.

- HTTP: `PUT /v1/projects/{name}`
- MCP tool: `update_project`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `root_directory` | optional | Where in the repository the project lives, such as web/site; empty for the repository's root |
| `production_branch` | optional | The branch whose deploys go to production from the next deploy; every other branch deploys a preview |
| `freeze_previews` | optional | When its previews freeze once nobody opens them: idle minutes (1 to 10080), never, or default (the platform's) |
| `freeze_production` | optional | When production freezes once nobody opens it: idle minutes (1 to 10080), never, or default (never) |
| `memory_production` | optional | How much memory each running instance of production gets, from its next deploy: whole megabytes (128 to 65536), or default (512). Next.js needs 256 or more |
| `memory_previews` | optional | How much memory each running instance of a preview gets, from its next deploy: whole megabytes (128 to 65536), or default (256). Next.js needs 256 or more |
| `install_command` | optional | The project's own install command, used where the repository's vercel.json sets none; "" clears it |
| `build_command` | optional | The project's own build command, used where the repository's vercel.json sets none; "" clears it |
| `output_directory` | optional | The project's own output directory, inside the project's, used where the repository's vercel.json sets none; "" clears it |
| `dev_command` | optional | The project's own development command for weft dev, used where the repository's vercel.json sets none; "" clears it |
| `dockerfile_path` | optional | Relative Dockerfile path inside the project (such as ci_cd/Dockerfile), or `none` to skip root Dockerfile detection and use native framework detection; "" clears it |
| `node_version` | optional | Node version for builds (20, 22.x, 22.14.0, lts/*); wins over engines.node, .nvmrc and .node-version. Omit or "" / auto for auto-detect (repo pin, else Node 22 LTS) |
| `branch_previews_enabled` | optional | Whether pushes and pull requests to non-production branches create preview deployments: on or off (default on). Production branch pushes always deploy |
| `auto_deploy` | optional | Whether GitHub pushes create deployments: on or off (default on). Manual deploys still build when off |
| `worker_only` | optional | Whether a Dockerfile project's one process is a background worker with no HTTP PORT: on or off (default off). Applies from the next deploy |
| `uptime_alerts_enabled` | optional | Whether production down/up is mailed for this project: on or off (default on) |
| `uptime_recovery_alerts` | optional | Whether recovery (back up) mails are sent after a mailed down: on or off (default on) |
| `downtime_alert_delay_seconds` | optional | Continuous downtime before a production-down mail, in seconds; default clears the override |
| `pause_alerts_during_deploy` | optional | Whether deploys pause uptime mail: on, off, or default (inherit the team) |

## `weft projects delete`

Delete a project: its deployments, variables, domains and the rest go with it, its apps stop, and its servers get their memory back; a person or the operator only, never an agent token.

- HTTP: `DELETE /v1/projects/{name}`
- MCP tool: `delete_project`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft projects stop`

Stop a project: its production, previews, workers, crons and background jobs, until it is started again. Its variables, domains and deployments stay, and a push does not start it; a person or the operator only, never an agent token.

- HTTP: `POST /v1/projects/{name}/stop`
- MCP tool: `stop_project`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft projects start`

Start a stopped project again as it was: nothing is built, and its production and previews run the deployments they had; a person or the operator only, never an agent token.

- HTTP: `POST /v1/projects/{name}/start`
- MCP tool: `start_project`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft deploy`

Deploy a branch of a project; production's branch goes live when its build is ready, unless a newer deploy is live or production was rolled back.

- HTTP: `POST /v1/projects/{name}/deployments`
- MCP tool: `deploy`
- Token: one that reaches the project; production's for the production branch

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `branch` | optional | The branch to deploy (default: the production branch) |
| `commit` | optional | The commit to deploy, by its full id (default: the branch's latest) |
| `upload` | optional | A folder uploaded with uploads.create, in place of a commit: what `weft deploy --folder` sends |
| `dry_run` | flag | Say what would happen, and change nothing |

## `weft deployments list`

List a project's deployments, newest first, with the one production serves.

- HTTP: `GET /v1/projects/{name}/deployments`
- MCP tool: `list_deployments`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft deployments logs`

Read what a deployment's build printed, with secrets redacted: the newest 2,000 lines of each of a project's 50 newest builds.

- HTTP: `GET /v1/projects/{name}/deployments/{id}/logs`
- MCP tool: `get_build_log`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `id` | required | The deployment's id |
| `after` | optional | Only lines after this one (a `seq`, or `next` from the last read), to follow the build |
| `lines` | optional | How many lines at most: the newest, or the first after `after` (default and at most 2000) |

## `weft promote`

Point production at a ready deployment: one of production's without rebuilding while its server has its build; a preview built again first, with production's variables and key.

- HTTP: `POST /v1/projects/{name}/deployments/{id}/promote`
- MCP tool: `promote_deployment`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `id` | required | The deployment's id |

## `weft rollback`

Move production back to the deployment it served before, without rebuilding while its server has its build; it stays there until a deployment is promoted.

- HTTP: `POST /v1/projects/{name}/rollback`
- MCP tool: `rollback`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft previews remove`

Remove a branch's preview at once: its address stops answering and its app stops, until the branch is deployed again; what production serves or can be rolled back to stays.

- HTTP: `POST /v1/projects/{name}/previews/remove`
- MCP tool: `remove_preview`
- Token: one that reaches the project; production's for the production branch

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `branch` | required | The branch whose preview goes, never the production branch |

## `weft env list`

List a project's environment variables and the environments each is set for, never their values.

- HTTP: `GET /v1/projects/{name}/env`
- MCP tool: `list_env`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft env set`

Set an environment variable for production, previews or both, and deploy again what each runs.

- HTTP: `PUT /v1/projects/{name}/env/{key}`
- MCP tool: `set_env`
- Token: one that reaches the project; production's when it sets production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `key` | required | The variable's name: letters, digits and `_`, such as DATABASE_URL |
| `value` | required | The value, kept encrypted; empty, each environment named keeps the one it has |
| `environments` | optional | production, preview, or both comma-separated (default: both) |
| `only` | flag | Take the value away from every environment not named |
| `dry_run` | flag | Say what would happen, and change nothing |
| `no_redeploy` | flag | Change the variable only: what runs keeps its values until its next deploy |

## `weft env unset`

Remove an environment variable from every environment, and deploy again what each runs.

- HTTP: `DELETE /v1/projects/{name}/env/{key}`
- MCP tool: `unset_env`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `key` | required | The variable's name: letters, digits and `_`, such as DATABASE_URL |
| `dry_run` | flag | Say what would happen, and change nothing |
| `no_redeploy` | flag | Change the variable only: what runs keeps its values until its next deploy |

## `weft env pull`

Show every environment variable's value in one environment, as a .env file.

- HTTP: `GET /v1/projects/{name}/env/values/{environment}`
- MCP tool: `pull_env`
- Token: one that reaches the project; production's for production's values

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `environment` | required | production or preview |

## `weft env copy-from`

Copy variables from another project on the same team, resealing server-side (never returns values).

- HTTP: `POST /v1/projects/{name}/env/copy-from`
- MCP tool: `copy_env_from`
- Token: one that reaches the project; production's for production's values

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `from` | required | The source project's name on this team |
| `environment` | required | production or preview: which environment to copy |
| `keys` | optional | Names to copy, comma-separated; absent means every variable in that environment |
| `overwrite` | flag | Replace names the target already has (default: false) |
| `dry_run` | flag | Say what would happen, and change nothing |
| `no_redeploy` | flag | Change the variable only: what runs keeps its values until its next deploy |

## `weft env export`

Email an encrypted .env for one environment; the HTTP answer is only the one-time key (never values or the blob).

- HTTP: `POST /v1/projects/{name}/env/export`
- MCP tool: `export_env`
- Token: one that reaches the project; production's for production's values

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `environment` | required | production or preview |

## `weft domains add`

Add a custom domain to a project: production answers on it once its DNS points at the server.

- HTTP: `POST /v1/projects/{name}/domains`
- MCP tool: `add_domain`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `domain` | required | The domain, such as www.example.com |

## `weft domains list`

List a project's custom domains.

- HTTP: `GET /v1/projects/{name}/domains`
- MCP tool: `list_domains`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft domains remove`

Remove a custom domain from a project; it stops answering.

- HTTP: `DELETE /v1/projects/{name}/domains/{domain}`
- MCP tool: `remove_domain`
- Token: one that reaches the project's production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `domain` | required | The domain to remove |

## `weft bypass create`

Make a token that opens a project's protected previews from CI, Playwright or an agent; shown once.

- HTTP: `POST /v1/projects/{name}/bypass-tokens`
- MCP tool: `create_bypass_token`
- Token: one that reaches the project; production's for a token that opens production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `scope` | optional | previews (the default), or previews-and-production |

## `weft bypass list`

List a project's bypass tokens (their ids and scopes; tokens are never shown again).

- HTTP: `GET /v1/projects/{name}/bypass-tokens`
- MCP tool: `list_bypass_tokens`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft bypass revoke`

Revoke a bypass token; routers refuse it from their next refresh.

- HTTP: `DELETE /v1/projects/{name}/bypass-tokens/{id}`
- MCP tool: `revoke_bypass_token`
- Token: one that reaches the project; production's for a token that opens production

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `id` | required | The token's id, from `weft bypass list` |

## `weft logs`

Read what a project's processes printed, every process in one stream, with secrets redacted.

- HTTP: `GET /v1/projects/{name}/logs`
- MCP tool: `get_logs`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `after` | optional | Only lines after this one (a `seq`, or `next` from the last read), to follow the stream |
| `lines` | optional | How many lines at most (default 100, at most 1000) |

## `weft logs --whole`

Read every line a project's processes printed that its servers still keep (14 days and 256 MB on each), with secrets redacted: a link to each server that routes one of its apps, read from that server's router, good for five minutes; `weft logs --whole` reads them all and merges their lines by time.

- HTTP: `GET /v1/projects/{name}/logs/whole`
- MCP tool: `get_whole_log`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft run`

Run a shell command once against a deployment (a migration, a seed script), on the server that runs its app, in a copy of its build with its variables; then read what it prints and how it ended with `runs.get`.

- HTTP: `POST /v1/projects/{name}/runs`
- MCP tool: `run_command`
- Token: one that reaches the project; production's unless the deployment named is a preview

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `command` | required | The shell command, as `sh -c` takes it, at most 4096 bytes |
| `deployment` | optional | The deployment to run it against (its id) [default: production's] |

## `weft runs get`

Read a run: how far it has got, its exit code once it ends, and what it printed, with secrets redacted.

- HTTP: `GET /v1/projects/{name}/runs/{id}`
- MCP tool: `get_run`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `id` | required | The run's id, from `runs.create` |
| `after` | optional | Only lines after this one (a `seq`, or `next` from the last read), to follow the run |

## `weft metrics`

Read what a project's apps did by the minute: requests by how they were answered, p50 and p95 latency, bytes sent, CPU and memory, summed across its deployments and servers, kept for a day.

- HTTP: `GET /v1/projects/{name}/metrics`
- MCP tool: `get_metrics`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |
| `deployment` | optional | Only this deployment's minutes (its id) |
| `minutes` | optional | How many minutes back, the one in progress included (default 60, at most 1440) |

## `weft metrics --full`

Read a project's full metrics, which its servers keep for 14 days: requests, latency and bytes by the minute, the busiest routes and the slowest requests; a link to each server that routes one of its apps, read from that server's router (add `&minutes=N`, at most 20160), good for five minutes; `weft metrics --full` reads them all and adds them up.

- HTTP: `GET /v1/projects/{name}/metrics/full`
- MCP tool: `get_full_metrics`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft uptime`

Read whether a project's production is up and since when, as Weft's checks from outside find it once a minute: the share of the last day's checks it answered, its outages of the last 30 days and the last hour's checks.

- HTTP: `GET /v1/projects/{name}/uptime`
- MCP tool: `get_uptime`
- Token: any that reaches the project, an agent token for its previews included

| Input | | What it is |
| --- | --- | --- |
| `name` | required | The project's name |

## `weft whoami`

Say who the API takes you to be: a member's GitHub login, or the operator's token.

- HTTP: `GET /v1/me`
- MCP tool: `whoami`
- Token: any

## `weft members add`

Add someone to the team by GitHub login: they can sign in, use the API and open previews.

- HTTP: `POST /v1/members`
- MCP tool: `add_member`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `login` | required | A GitHub login, such as octocat |

## `weft members list`

List the team's members.

- HTTP: `GET /v1/members`
- MCP tool: `list_members`
- Token: a person's or the operator's; never an agent token

## `weft members remove`

Remove someone from the team: their tokens and sessions stop on their next request.

- HTTP: `DELETE /v1/members/{login}`
- MCP tool: `remove_member`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `login` | required | A GitHub login, such as octocat |

## `weft servers connect`

Connect a server over SSH: Weft makes it a key of its own and says how to add it.

- HTTP: `POST /v1/servers`
- MCP tool: `connect_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `host` | required | The server's host name or IP address |
| `user` | optional | The user to connect as [default: root] |
| `port` | optional | The SSH port [default: 22] |
| `keep_key` | flag | Weft keeps its SSH key to the server. Left out or false, Weft takes the key off again once the server's agent has called in after the install |

## `weft servers install-script`

The script that installs Weft on a connected server, to run there as root.

- HTTP: `GET /v1/servers/{id}/install-script`
- MCP tool: `get_install_script`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers connect` |

## `weft servers install`

Install Weft on a connected server over SSH: check it first, then install the agent and router.

- HTTP: `POST /v1/servers/{id}/install`
- MCP tool: `install_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers connect` |
| `password` | optional | A one-time password for the user Weft connects as, to add Weft's key with and never kept: `--password` reads it from WEFT_SSH_PASSWORD or one piped line, never an argument |
| `keep_key` | flag | Weft keeps its SSH key to the server from now on. Left out or false, the choice made earlier stands: `weft servers revoke-key` is the way to give a kept key up |

## `weft servers list`

List the servers whose agents have connected, and whether each is online.

- HTTP: `GET /v1/servers`
- MCP tool: `list_servers`
- Token: a person's or the operator's; never an agent token

## `weft servers diagnose`

Bundle what Weft knows of a server for support: its agent's health, the apps on it and what is moving, where the team's builds are kept, and the recent activity that names it; nothing secret.

- HTTP: `GET /v1/servers/{id}/diagnose`
- MCP tool: `diagnose_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft servers remove`

Remove a server Weft did not make: refused while apps run on it or a marketplace service is on it; Weft takes itself off it over SSH, forgets its key and answers its agent no more.

- HTTP: `POST /v1/servers/{id}/remove`
- MCP tool: `remove_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft servers drain`

Drain a server: it takes no new apps, and its apps move to the team's other servers one at a time, with no request failing; the marketplace services on it stay there and go on running; refused when an app was deployed from a folder and the team's bucket does not hold its build, when its next app fits on no other server, or when one is moving onto it.

- HTTP: `POST /v1/servers/{id}/drain`
- MCP tool: `drain_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft servers undrain`

Stop draining a server: it takes apps again; the move under way off it goes on to its end, nothing more moves off it, and the apps already moved stay moved.

- HTTP: `POST /v1/servers/{id}/undrain`
- MCP tool: `undrain_server`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft servers rotate-key`

Replace the SSH key Weft holds for a server: the new one goes on and is checked before the old one comes off, so Weft is never locked out; after a revoke, says how to add the new one by hand.

- HTTP: `POST /v1/servers/{id}/rotate-key`
- MCP tool: `rotate_server_key`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft servers revoke-key`

Forget the SSH key Weft holds for a server and take it off the server; its agent carries on over its own connection, and a server Weft cannot reach has the key forgotten all the same.

- HTTP: `POST /v1/servers/{id}/revoke-key`
- MCP tool: `revoke_server_key`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The server's id, from `weft servers list` |

## `weft tokens create`

Make a token for an agent that reaches one project's previews, or its production too, for some days; shown once.

- HTTP: `POST /v1/tokens`
- MCP tool: `create_token`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `name` | required | What the agent is called, such as claude |
| `project` | required | The one project it reaches |
| `reach` | optional | previews (the default) or production |
| `days` | optional | How many days it works for (default 30, at most 365) |

## `weft tokens list`

List the team's tokens: whose each is, what it reaches and when it stops, never the token.

- HTTP: `GET /v1/tokens`
- MCP tool: `list_tokens`
- Token: a person's or the operator's; never an agent token

## `weft tokens revoke`

Stop a token on its next request.

- HTTP: `DELETE /v1/tokens/{id}`
- MCP tool: `revoke_token`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The token's id, from `weft tokens list` |

## `weft alerts`

List the addresses the team's alerts are mailed to, each confirmed or waiting for someone to open the link mailed to it.

- HTTP: `GET /v1/alerts`
- MCP tool: `list_alert_addresses`
- Token: a person's or the operator's; never an agent token

## `weft alerts add`

Mail the team's alerts (a server offline or back, production down or back up, a Weft release that broke apps, the servers limit near, a takedown) to an address, once someone opens the link mailed to it and confirms.

- HTTP: `POST /v1/alerts`
- MCP tool: `add_alert_address`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `address` | required | The email address, such as ops@example.com |

## `weft alerts remove`

Stop mailing the team's alerts to an address, at once.

- HTTP: `DELETE /v1/alerts/{address}`
- MCP tool: `remove_alert_address`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `address` | required | The email address, from `weft alerts` |

## `weft alerts settings`

Show the team's defaults for production uptime mail: how long downtime waits before a mail, and whether deploys pause those mails.

- HTTP: `GET /v1/alerts/settings`
- MCP tool: `get_alert_settings`
- Token: a person's or the operator's; never an agent token

## `weft alerts settings set`

Change the team's defaults for production uptime mail (projects may override each).

- HTTP: `PUT /v1/alerts/settings`
- MCP tool: `update_alert_settings`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `downtime_alert_delay_seconds` | optional | Continuous downtime before a production-down mail, in seconds (60–3600; default 300) |
| `pause_alerts_during_deploy` | optional | Whether deploys and promotions pause uptime mail: on or off (default on) |

## `weft webhooks`

List the team's outbound webhooks: each HTTPS address and the events it receives. The signing secret is not in this list.

- HTTP: `GET /v1/hooks`
- MCP tool: `list_webhooks`
- Token: a person's or the operator's; never an agent token

## `weft webhooks create`

Name an HTTPS address that receives Standard Webhooks when a deploy starts or ends, or a server goes offline or needs attention. The signing secret is shown once, in this answer.

- HTTP: `POST /v1/hooks`
- MCP tool: `create_webhook`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `url` | required | The HTTPS address to POST events to, with no username or password and not a private or local address |
| `events` | required | Event types, separated by commas: deploy.started, deploy.succeeded, deploy.failed, server.offline, server.hygiene_alert |

## `weft webhooks show`

Show one outbound webhook. The signing secret is not in this answer.

- HTTP: `GET /v1/hooks/{id}`
- MCP tool: `get_webhook`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The webhook's id, from `weft webhooks` |

## `weft webhooks update`

Change an outbound webhook's address, the events it receives, or whether it is on. A field left out stays as it is.

- HTTP: `PUT /v1/hooks/{id}`
- MCP tool: `update_webhook`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The webhook's id, from `weft webhooks` |
| `url` | optional | The HTTPS address to POST events to, with no username or password and not a private or local address |
| `events` | optional | Event types, separated by commas, replacing the ones it receives |
| `enabled` | optional | Whether the webhook receives events: on or off |

## `weft webhooks delete`

Remove an outbound webhook. Deliveries already queued are not sent.

- HTTP: `DELETE /v1/hooks/{id}`
- MCP tool: `delete_webhook`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The webhook's id, from `weft webhooks` |

## `weft webhooks rotate`

Replace an outbound webhook's signing secret. The new secret is shown once, and the previous one stops working.

- HTTP: `POST /v1/hooks/{id}/rotate`
- MCP tool: `rotate_webhook_secret`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The webhook's id, from `weft webhooks` |

## `weft webhooks test`

Queue a test delivery to an outbound webhook. It is of the first event the webhook asked for when none is named.

- HTTP: `POST /v1/hooks/{id}/test`
- MCP tool: `test_webhook`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The webhook's id, from `weft webhooks` |
| `event` | optional | The event to send; the first the webhook asked for when left out |

## `weft webhooks deliveries`

List an outbound webhook's recent deliveries, newest first: the event, whether it was sent, and the last error.

- HTTP: `GET /v1/hooks/{id}/deliveries`
- MCP tool: `list_webhook_deliveries`
- Token: a person's or the operator's; never an agent token

| Input | | What it is |
| --- | --- | --- |
| `id` | required | The webhook's id, from `weft webhooks` |

## On this machine only

These run where `weft` runs and are no API operation, so no MCP tool:

- `weft mcp`: Serve every operation as an MCP tool over stdin and stdout, for coding agents
- `weft link`: Link this folder to a project, so commands here may leave it out; unnamed, the one of its GitHub remote
- `weft dev`: Run the app here with the project's preview variables, at a local URL named like its preview
- `weft reference`: Print every command and MCP tool as Markdown: what each does, its route, inputs and the token it needs
- `weft login`: Sign in with GitHub in the browser, and keep a token of your own for this control plane
- `weft logout`: Forget the token `weft login` kept for this control plane
