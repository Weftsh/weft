# 7–8. The control plane down, then back on Postgres

Take the three addresses first, as `r` cannot ask for them while the control plane is down, and give it these:

```sh
source tools/e2e/env.sh
SITE=$(host site.weft.localhost) SHOP=$(host shop.weft.localhost)
PREVIEW=$(host feature-login--shop.preview.weft.localhost)
```

Stop `weft-control-plane`: both apps still answer through the router, the preview still answers 401, and the
CLI says it cannot reach the control plane. Start it again with `WEFT_FREEZE_PREVIEWS_AFTER=1`: projects and
deployments are all there. After a minute idle the preview's process stops; a request without sign-in does not
wake it; one with a bypass token wakes it (222 ms on the last run).

Last run 7 December 2026, on the stack as it had run all day: the control plane stopped with SIGTERM, then for the
next few seconds, the agent failing each call in, `site.weft.localhost` answered 200 `<h1>site v1</h1>` three times
and `shop.weft.localhost` 200, `feature-login--shop.preview.weft.localhost` 401 without sign-in, and `weft deployments
list shop` exited 7, "cannot reach the control plane at http://127.0.0.1:4700: io: Connection refused". Started again
(`tools/e2e/down.sh`, then `up.sh` on the same Postgres): five projects and `shop`'s deployments were all there, both
productions answered 200 and the preview 401. `specs/features/control-plane-down.feature` holds the same promise on
every run, the control plane really stopped (its connections closed, its port refusing) and started again.

## Last run

- Date: 2026-12-07
- Flow 7: With the control plane down, apps serve and previews stay protected (and `control-plane-down.feature`)
- Result: Pass

- Date: 2026-12-02
- Flow 8: Restart on Postgres keeps everything; an idle preview freezes and wakes
- Result: Pass
