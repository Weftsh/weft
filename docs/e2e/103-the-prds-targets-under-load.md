# 103. The PRD's targets under load

## Last run

- Date: 2026-12-07
- Flow: The PRD's targets under load (decision 0118): `tools/load-test.sh`, this tree built as a release, a control plane, an agent and a router on :4770 and :8170, a static site and nine apps deployed through the CLI; an app asked directly and through the router, 2000 requests one at a time and 2000 sixteen at a time, overhead at the 95th percentile 0.16 ms and 0.71 ms, the static site 0.29 ms; the shop set to freeze after a minute and fifty visitors at once each time it froze, three times, all 150 answered by the app, 817 ms at the 95th percentile (a cold start); the agent's peak 11 MB, the router's 16 MB
- Result: Pass, after two fixes in the router: Nagle's algorithm held a proxied body behind the visitor's delayed acknowledgement (41 ms at the 95th percentile), and requests a wake let go together could be handed upstreams from before it, no replica (503) or the one stopped as it froze (502)
