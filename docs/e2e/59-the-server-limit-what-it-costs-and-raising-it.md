# 59. The server limit, what it costs, and raising it

A control plane on :4790 with data in Postgres (a throwaway server, migrations run to 43), the cloud stand-in
(`tools/e2e/cloud.mjs`) on :4792 answering for Hetzner with its price list, a GitHub stand-in on :4793 for octocat's
sign-in, and srv_own, whose calls to the control plane were made by hand as its agent makes them (curl, the agent
token read from a file), claiming with 600 MB and given a production of 512 MB.

```sh
weft clouds connect hetzner --region fsn1 --max-servers 2   # HCLOUD_TOKEN from a file, never on the command line
# srv_own claims with 600 MB and is given a production of 512: the autoscaler adds a server on its next look
weft clouds list; weft servers create hetzner; weft clouds list; weft servers create hetzner
weft clouds limit hetzner 1; weft clouds limit hetzner 0; weft clouds limit hetzner 4; weft clouds list --json
weft mcp   # tools/call set_cloud_limit with 1, then 3
weft clouds connect hetzner --region fsn1 --max-servers 1
# in Chromium as octocat: the Servers page at 1280 and 390 wide, then "Raise to 5"
```

Connecting said "Connected hetzner in fsn1: Weft may run up to 2 servers there, about €9.02 a month at most: €4.51
each." The autoscaler added a server ("apps set aside 512 of 600 MB on active servers (85%), above 80%") and wrote,
once, "added srv_… in hetzner, near its limit: 1 of 2 servers, so one more and Weft adds no more; raise it with `weft
clouds limit hetzner 4`". The list then said hetzner was near its limit with the same command, and after a second
server "hetzner is at its limit of 2: Weft adds no servers, and apps keep serving on what exists". A third create
exited 6. `weft clouds limit hetzner 1` exited 6 with "hetzner runs 2 of Weft's servers: set at least 2, or remove
servers first", and 0 exited 3; 4 said "hetzner may now run up to 4 servers, about €18.04 a month at most: €4.51 each."
and the JSON had `price_cents` 451, `EUR`, `headroom` room and `raise_to` 6. Through MCP, 1 was refused as a conflict
and 3 was set (near, €13.53); connecting again with `--max-servers 1` exited 6. Postgres held `hetzner|3|451|EUR`. On
the Servers page the account read "2 of at most 3 servers running · up to €13.53 a month" with "Near its limit: one
more server and Weft adds no more." and the button "Raise to 5 · up to €22.55 a month", with no sideways scroll at
phone width; the click said "hetzner may now run up to 5 servers, about €22.55 a month at most: €4.51 each." and the
row became "2 of at most 5 servers running · up to €22.55 a month". The activity log had each change of the limit, by
the operator's token (CLI and MCP) and by octocat (the page), and none of the refused ones. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: The server limit, what it costs, and raising it: a Hetzner account connected through the cloud stand-in with its price; the autoscaler's entry near the limit, written once; the list near and at the limit; a limit below the servers kept refused (CLI, MCP, connecting again); raised by the CLI, by MCP and by one click on the Servers page at desktop and phone widths; the price and limit kept in Postgres (migration 43)
- Result: Pass (decision 0073)
