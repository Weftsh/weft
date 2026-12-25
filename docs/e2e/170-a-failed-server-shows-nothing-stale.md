# 170. A failed server shows nothing stale

A server that has gone offline says nothing of what its apps were doing when it was last heard from, nor room for apps
it does not take: its last word may be younger than three minutes, and a failed server's apps run elsewhere (decision
0177). The dashboard says under its red badge what becomes of the apps still on it. Set up as for 169, with the
dashboard built (`pnpm --dir web/dashboard build`) and the control plane started with `WEFT_DASHBOARD_DIR` and GitHub's
sign-in pointed at `node tools/e2e/github.mjs 4791`:

```sh
# stop srv_two's whole machine as in 167, then:
$W activity       # started shop's production again on srv_one: srv_two stopped answering …
$W servers list   # srv_two offline, 0/4096 MB, no "1 running" and no room
# open /servers signed in as octocat, at 1280 and 390 px:
#   srv_two: "It takes no apps until it is back." / "Runs nothing", no room line
# kill srv_one's agent alone:
#   srv_one: "Its apps keep serving while its router answers, and start on the team's other servers if it stops. …"
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A failed server shows nothing stale in the dashboard or the CLI (decision 0177): set up as for 169, the dashboard built and served by the control plane, GitHub's sign-in answered by `tools/e2e/github.mjs`, signed in as octocat, and `WEFT_UPTIME_VIA=http://127.0.0.2:80`. shop, placed on srv_two, answered "hello from shop"; the Servers page read srv_one "Runs nothing yet" and srv_two "Runs shop", "1 running". srv_two's machine stopped at once: 21 s later the log said "started shop's production again on srv_one: srv_two stopped answering" ("its agent has not called for 30 s and its router did not answer"), shop answered at 127.0.0.1, and 49 s after that "srv_two went offline and its router does not answer: any apps it ran were started again on the team's other servers". `weft servers list` read srv_two offline, 0 of 4096 MB, with no "1 running" (its last word, three minutes fresh, had said shop ran there), and the deployments shop running. The Servers page put "It takes no apps until it is back." over "room for 8 more productions or 16 more projects' previews" for srv_two: fixed, an offline server offers no room, and with the control plane built and started again the line was gone. Then srv_one's agent alone was killed, its router left up: 57 s later "srv_one went offline and its router does not answer: its apps stay on it until it is back, or until another of the team's servers takes them", while shop still answered at 127.0.0.1: only the address `WEFT_UPTIME_VIA` names is asked, so srv_one was judged on its agent's silence alone. The page read srv_one "Its apps keep serving while its router answers, and start on the team's other servers if it stops. Deploys to them wait until it is back.", "512 MB of 2,048 MB set aside", "Runs shop", and srv_two "It takes no apps until it is back.", "Runs nothing", at 1280 and 390 px, neither scrolling sideways
- Result: Pass, after a fix
