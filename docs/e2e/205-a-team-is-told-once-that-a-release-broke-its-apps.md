# 205. A team is told once that a release broke its apps, and which

## Last run

- Date: 2026-12-24
- Flow: A team is told once that a release broke its apps, and which (decision 0069): the e2e stack on Postgres with `WEFT_RELEASE_VERSION` set, a server played with `curl` on `/v1/agent/claim`, since no agent says it yet, and `zebrafinch`, a project of another team, put in the database. The server took 1.4.0, ran it and said that it broke the apps of shop, api, zebrafinch and shop again: told `go_back`, twice, and `weft activity` said once "srv_w1 goes back to the Weft release it ran before 1.4.0", with "shop, api and 1 more answered before it took 1.4.0, and have not for ten minutes since". On 1.7.0, with an address confirmed, six such claims at once: all six told `go_back`, one entry, one mail. `weft agents rollout` said "3 app(s)" and named none; zebrafinch was in no log of the stack, no mail and no entry
- Result: Pass
