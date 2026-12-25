# 22. Held claims, timed

On a stack started with `WEFT_E2E_PROFILE=release`, after flows 1 and 2 have made `site` and `shop`, and with `W`
exported:

```sh
tools/bench/turnaround.py deploy site site.weft.localhost "site v1"        # served at about 0.1 s (was 4.9 s)
tools/bench/turnaround.py deploy shop shop.weft.localhost hello /cart      # about 0.5 s, most of it Node starting
# Commit "site v2" to $WEFT_E2E/work/site, push it to $WEFT_E2E/git/acme/site.git, deploy it, then with V1 the oldest:
tools/bench/turnaround.py switch site.weft.localhost "site v1" -- promote site $V1   # about 0.02 s (was 5.0 s)
tools/bench/turnaround.py switch site.weft.localhost "site v2" -- rollback site      # about 0.02 s (was 1.05 s)
tools/bench/turnaround.py logs shop shop.weft.localhost /cart              # under a second (was up to 5 s)
```

Then start a second control plane on :4710 with the same environment as the first (`WEFT_LISTEN=127.0.0.1:4710`)
and run the switches with `WEFT_API_URL=http://127.0.0.1:4710`: the agent, holding its claim on :4700, hears
through Postgres as fast. Cut every connection (`select pg_terminate_backend(pid) from pg_stat_activity where pid
<> pg_backend_pid()`) and run them again: both control planes `LISTEN` again within a second and nothing is
slower. A deploy made after a rollback goes "Ready" and is not served until promoted (decision 0040).
`node tools/bench/http.mjs` times the API and the router themselves: on the same stack `GET /v1/projects` was p50
0.5 ms (8,600 a second at 32 at once) and a static page through the router p50 0.2 ms (12,000 a second). An idle
agent used 0.2% of a CPU. A page of the site over 1 KB (commit a long `public/index.html` and deploy it) comes back from
`r site.weft.localhost / -H "Accept-Encoding: gzip" -D -` with `content-encoding: gzip`, `vary: Accept-Encoding`,
an `etag` and `cache-control: public, max-age=0, must-revalidate`; the same request with `If-None-Match` set to that
tag is a `304` of no body (decision 0044): 5,057 bytes went as 122, and the gzipped path ran as fast as the plain one.
`node web/dashboard/scripts/visit-timing.mjs` (add `slow` for 1.6 Mbps and 150 ms) times
the dashboard's first visit and two after it: 157 KB, 336 ms to the load event (1.2 s on the slow link), then about
1 KB each, a `304`; with the build's compressed copies removed it was 573 KB and 714 ms (3.3 s).
`node web/dashboard/scripts/flow-timing.mjs` (same `slow`) signs in through the GitHub stand-in and times what a
member waits for, each step to its data on screen: the projects page 200–210 ms, a project opened from the list
120–140 ms (320–520 ms before pages were opened without loading the page again), its variables tab 95–100 ms (580–630),
back to the projects 48 ms (240); on the slow link 390, 230, 180–210 and 48 ms. Last run 3 December 2026.
With `WEFT_E2E_DATABASE_DELAY_MS=70 tools/e2e/up.sh` the control plane's database is 70 ms a trip away, as
production's is, and the same script shows what its visitors wait for: the projects page 1.1–1.2 s, a project 2.3–2.4 s,
the servers page 2.4–2.5 s, opened, reloaded or in a new tab (180–250 ms with the database beside it).
`node web/dashboard/scripts/api-timing.mjs` times each call those pages make: `/v1/servers` 2.4–2.6 s, `/v1/me` 290 ms,
`/healthz` 1–3 ms. Last run 24 December 2026, on release builds.

## Last run

- Date: 2026-12-03
- Flow: Held claims, timed on release builds: from `weft deploy` to served (static, Node), a promote and a rollback at the router, made on this control plane and on a second one sharing its Postgres (also once every Postgres connection was cut), a request's line in `weft logs`; the dashboard's first and later visits on a throttled link, and moving between its pages signed in
- Result: Pass (decisions 0042, 0043): 0.08 s, 0.5 s, 0.02 s, 0.02 s, 0.8 s; 336 ms, then 1 KB; a project 130 ms, a tab 100 ms, back 48 ms
