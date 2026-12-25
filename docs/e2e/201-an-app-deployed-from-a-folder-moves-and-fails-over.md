# 201. An app deployed from a folder moves and fails over

## Last run

- Date: 2026-12-23
- Flow: An app deployed from a folder moves and fails over (decision 0096): this build's control plane in memory, a moto bucket, srv_a at 127.0.0.1 and srv_b at 127.0.0.2, each a real agent and router, apps as plain processes, each project's branch holding another app than the folder. shop, from a folder, on srv_a; `weft servers drain srv_a` with a visitor there ten times a second: 132 of 132 answered 200 "shop, from my folder", srv_b's log "took the build from the team's bucket: nothing was cloned or built". Deployed anew on srv_b, whose agent, router and apps were then killed: srv_a answered the new one 43 s later. blog, its build deleted from the bucket, then srv_a drained: within a second `weft activity` said "stopped moving blog's production to srv_b: it stays on srv_a", as "the bucket does not hold it", and srv_a went on answering. Neither agent cloned anything
- Result: Pass
