# 73. The whole log

The stack of flow 1 (`tools/e2e/up.sh`) on this tree. `acme/chatter`'s build prints `first-line of the build`, 7,000
`filler` lines and `last-line of the build`; its server prints `connecting to $DATABASE_URL` and each request.

```sh
source tools/e2e/env.sh
$W projects create chatter --repo acme/chatter
echo "postgres://admin:<a password>@db/chatter" | $W env set chatter DATABASE_URL
$W deploy chatter && ready chatter && r chatter.weft.localhost /hello
$W deployments logs chatter <id> | wc -l; $W logs chatter --lines 1000 | grep -c first-line
WEFT_LINKS_VIA=http://127.0.0.1:8080 $W logs chatter --whole | wc -l
$W --json logs chatter --whole
curl -H "Host: $(host chatter.weft.localhost)" 'http://127.0.0.1:8080/.weft/logs?grant=<the link's>'   # GET, HEAD, POST, then changed
weft mcp                                     # get_whole_log for chatter, then for a project that does not exist
$W logs chatter --whole                      # no WEFT_LINKS_VIA: chatter.weft.localhost resolves to nothing here
$W projects create quiet --repo acme/chatter && $W logs quiet --whole
```

The build log the control plane keeps had its 2,000 newest lines, ending `filler 5003` and lacking the first; the
stream's newest 1,000 lacked it too. The whole log, read in 0.02 s, had all 7,019 lines oldest first, from `build
started from nothing` and `first-line of the build` through `filler 7000`, `last-line of the build`, `connecting to
[redacted]` and `GET /hello`, with no line holding the password. `--json` printed one link, srv_a's, at
`https://chatter.weft.localhost/.weft/logs?grant=…`, good for five minutes. Through the router the link answered 200
`text/plain` (300 KB) with `no-store`, `nosniff`, `content-security-policy: sandbox`, `no-referrer` and `noindex`;
HEAD 200 with no body; POST 405; a grant with one character changed, no grant, or the link asked on shop's host, 404
"No such log here."; and the same link five minutes on, 404. MCP's `get_whole_log` gave the same kind of link, and an
error for a project that does not exist. Without `WEFT_LINKS_VIA` the CLI said `srv_a: ...` (the proxy refused the
name), "the whole log lacks the lines of the servers above" and exited 7, never printing the link; for a project no
server runs, "no server routes an app of quiet, so none keeps a whole log of it", exit 5, and `--json` an empty list.
In the dashboard at 1280 and 390 px, signed in as octocat, chatter's Logs tab had a "Whole log" button beside
"Following new lines"; it became "Open the whole log" (a new tab, no opener, no referrer), and that address, asked
through the router, showed 7,023 lines starting with the build's first, with nothing sideways and no console errors.
Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: The whole log: acme/chatter's 7,019 lines read from srv_a over a link good for five minutes, oldest first, a variable's value redacted; the link refused when changed, on another host and after five minutes; MCP's `get_whole_log`; the dashboard's Whole log button at 1280 and 390 px
- Result: Pass
