# 35. Each project's firewall

With the router started by `up.sh` (no trusted proxy, so this machine is the visitor):

```sh
$W projects create shop --repo acme/shop
$W firewall allow shop 198.51.100.0/24 && $W firewall block shop 198.51.100.66 && $W firewall show shop
$W deploy shop && ready shop
r shop.weft.localhost /cart -i               # 403 "This site does not take requests from your address."
sleep 75; $W logs shop | grep cron           # "GET /api/tick answered 200": the cron passes with the server's key
ls -l $E/data-a/local-key                    # -rw------- root, 64 hex characters
runc --root $E/data-a/containers/state exec <shop's container> ls $E/data-a/local-key   # no such file
```

Then the router again, as behind a proxy on this machine (`WEFT_TRUSTED_PROXIES=127.0.0.1/32`; `10.0.0.0/8,bogus`
stops it at start with "WEFT_TRUSTED_PROXIES: `bogus` is not an IP address or a range like 198.51.100.0/24"):

```sh
r shop.weft.localhost /cart -H "X-Forwarded-For: 198.51.100.4"                # 200 "shop v1 ..."
r shop.weft.localhost /cart -H "X-Forwarded-For: 198.51.100.66"               # 403: a block inside the allow wins
r shop.weft.localhost /cart -H "X-Forwarded-For: 203.0.113.7, 198.51.100.4"   # 200: the rightmost the proxy did not add
r shop.weft.localhost /cart -H "X-Forwarded-For: 198.51.100.4, 203.0.113.7"   # 403
$W firewall limit shop 3 --per 60            # then four requests as 198.51.100.4: 200, 200, 200, 429 Retry-After: 20
$W activity | grep firewall; $W uptime shop  # a line for each change by the operator's token; "22:27  up  403"
```

The router took each change within 3 seconds, and `weft mcp`'s `tools/call` of `get_firewall` gave the rules and the
limit as JSON. Uptime's checks come through the router from this machine, so the firewall answered them 403, which
counts as up (decision 0055). `weft firewall show` indented its rate-limit line differently from its rules, fixed
here.

Signed in as octocat, shop's Access tab had two rows more: "Addresses: Only 198.51.100.0/24, less 198.51.100.66." and
"Rate limit: Each address may send 3 requests a minute.", each opening its controls in place (the rules with "Take
away" beside each, a field with "Block" and "Let in"; requests and seconds with "Set the limit" and "Turn it off").
Looked at at 1280 and 390 px wide, light and dark, open and closed: nothing scrolls sideways. Last run 3 December
2026.

## Last run

- Date: 2026-12-03
- Flow: Each project's firewall: shop let in one range with one address in it blocked, before its deploy; this machine refused (403) and shop's cron each minute still run through the router with the server's own key (0600, unseen inside the app's container); the router behind a proxy it trusts (`WEFT_TRUSTED_PROXIES`), visitors placed by the rightmost address the proxy did not add, a bad range stopping it at start; a limit of 3 a minute giving the fourth request 429 with `Retry-After: 20` and another address its own; the MCP tool `get_firewall`; each change in `weft activity`; uptime reading the 403 as up; the dashboard's Access tab saying both and changing them
- Result: Pass (decision 0056)
