# 34. Whether production is up

`up.sh` sets `WEFT_UPTIME_VIA=http://127.0.0.1:8080`: every check goes to the router with production's name as its
host, since `*.weft.localhost` resolves to nothing a check could reach. With `counter`'s `main` in production, in a
container, the agent root:

```sh
$W uptime counter            # before the first check: "has not been checked yet: Weft checks ... once a minute"
sleep 60; $W uptime counter  # "up, since 21:14 UTC"; "21:14  up  200, 2 ms"
pkill -x weft-agent    # nothing restarts the app now (the agent leaves once its held claim ends)
runc --root $E/data-a/containers/state kill <counter's container> KILL
r counter.weft.localhost / -o /dev/null -w '%{http_code}\n'      # 502
sleep 60; $W uptime counter  # one failed check: still up, "21:15  DOWN  502, 0 ms"
sleep 60; $W uptime counter; $W activity
# the agent started again as up.sh starts it: it starts counter's container afresh
sleep 60; $W uptime counter; $W activity; $W uptime counter --json
```

After one failed check counter was still up; after the second, "counter's production is down, since 21:15 UTC",
its outage "still down (502)", 1 of 3 checks answered, and the activity log had one line by `weft`: "counter's
production is down: 502 from https://counter.weft.localhost/", saying why as "2 checks in a row found no answer
under 500" (reworded since: "got no answer or a server error").
Started again, the agent ran counter in a new container within seconds; the 21:17 check found it up, the outage
read "21:15 UTC: down 2 minutes (502)", and the activity log had one line more, "counter's production is back up
after 2 minutes (https://counter.weft.localhost/ answered 200 in 1 ms)", and no other. `--json` gave the same view,
and `weft mcp`'s `tools/call` of `get_uptime` (its schema takes `name`) answered it too. The control plane's log
said `a production went down or came back name=counter change=Down {...}` and `change=Up {...}` with
`down_for: 120.001s`, once each.

Signed in as octocat, counter's page said "Down since 21:15" in red beside production's address, and pointing at
it "Production is down: checks find 502. 1 of 3 checks in the last 24 hours found it up."; once back, "Up". Looked
at at 1280 and 390 px wide, light and dark: the badge stays beside the address, which wraps under the repository
on a phone when it must, and nothing scrolls sideways.

With `$W projects update counter --freeze-production 1`, counter froze a minute after its last visit, and a check
sent by hand (`curl -A Weft-Uptime/1 -H 'Host: counter.weft.localhost' 127.0.0.1:8080/`) got the router's own `200`
with `x-weft-frozen: 1`; the checks each minute found it up and left it asleep. The first try of this found the
restarted agent refusing the freeze (flow 12), fixed since.

Three things were fixed on the way: `weft uptime` said "1 minute ago" of a check four seconds old (it says "less
than a minute ago" now); the activity line said "found no answer under 500"; and the restarted agent above. Last
run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: Whether production is up: `counter` checked through the router once a minute (`WEFT_UPTIME_VIA`), up; its container killed with the agent stopped, 502 to a visitor, still up after one failed check and down after two, since the first, with one line in `weft activity`; the agent started again, up at the next check, the outage over after 2 minutes and one line more; `--json` and the MCP tool `get_uptime`; frozen, a check answered by the router without waking it; the dashboard's "Up" and "Down since 21:15" beside production's address
- Result: Pass (decision 0055), after three fixes: "1 minute ago" for a check seconds old, an activity line that read badly, and a restarted agent refusing every freeze and wake (flow 12)
