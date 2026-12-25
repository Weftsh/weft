# 9. A second server

Start `weft-agent` as `srv_b` with `WEFT_MEMORY_MB=8192` and a router on :8081. A new project lands on `srv_b`
(the most free memory, with neither server at work), answers on :8081 and is 404 on :8080; `weft servers list` shows what
each server holds. While `srv_b` builds something slow, a new project lands on `srv_a`, as `weft deploy --dry-run` says.
Two new projects with slow builds, deployed at once with both servers idle, get a server each (decision 0247).

## Last run

- Date: 2026-12-02
- Flow: A second server: a new app placed by free memory, routed only where it runs
- Result: Pass
