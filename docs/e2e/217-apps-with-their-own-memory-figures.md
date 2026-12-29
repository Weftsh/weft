# 217. Apps with their own memory figures

What a project's memory setting does (decision 0257), from a server with 200 MB left to an agent of the release before:
what each container is held to, what is set aside, and that the app answers all along. Run it before a release that
changes any of that. It takes real containers: as root with runc, `/dev/net/tun` open to all (`tools/known.sh tun`), and
half an hour, ten minutes of it a wait. Flow 216 has the move alone.

```sh
WEFT_E2E_MEMORY_MB=712 tools/factory/stack.sh up && source tools/e2e/env.sh
more() { WEFT_E2E_PROXY=1 WEFT_RUNTIME=containers WEFT_MEMORY_MB=$2 tools/e2e/server.sh start $1; }
held() { find /sys/fs/cgroup -path "*weft*/$1.*" \( -name memory.limit_in_bytes -o -name memory.max \) -exec grep -H . {} +; }    # by the project's id
```

"apps run in containers, each held to its limits" stands in `agent-a.log`, or stop here. The repositories are small ones made
in `$WEFT_E2E/git/acme`, as `tools/e2e/repos.sh` does: tiny (a Procfile with a `web` and a `worker`), promo (`main` and a branch
`next`, answering v1 and v2), glutton (`/some` keeps 80 MB, `/more` takes 16 MB forty times a second), elder and plain (plain Node
servers) and nextapp (Next.js 15 with a page rendered at each request and a route handler).

1. **Placed by its figure.** Deploy site: 200 MB are left. `$W projects create tiny --repo acme/tiny`,
   `$W projects update tiny --memory-production 128`, `$W deploy tiny`. Both its containers are held to 134217728, and
   `$W servers list` says 640/712 MB: 128 once, however many processes. Deploy shop, which sets nothing: it waits, "no server
   labelled `prod` has 512 MB free (the most free is 72 MB)", and goes to srv_b after `more b 2048`.
2. **Nothing before the deploy.** Set tiny to 160: `held` and each container's `cgroup.procs` stay as they were, and
   `$W projects get tiny` says "production 160 MB from its next deploy (128 MB now)". Deploy: 167772160.
3. **More than its server has.** Ask srv_a's router for tiny every second, set 1024 and deploy: "it moves to srv_b first", then
   1073741824 on srv_b, and only 200.
4. **More than any server has free.** Once `$W servers list` names no move (ten minutes), set 1800 and deploy: srv_b has 2048
   in all, but 1536 for tiny (512 free, and the 1024 tiny holds there). It waits and says why, tiny answers from the same
   processes. Set 1350, which fits: the same deploy goes on by itself.
5. **Less, and the deploy fails.** Set 128, push a `server.js` that exits, deploy: it fails, and the version before has its
   processes and its figure, and answers.
6. **A preview promoted.** `more d 3072`; promo at 128 in production. Deploy `next`: 268435456. `$W promote promo <its id>`, then
   `$W rollback promo`: what production serves is held to 134217728 each time.
7. **Over its memory.** glutton at 128: ask for `/some`, wait a minute, ask for `/more`. `$W logs glutton`, `$W deployments list
   glutton` and the project's page say it went over its 128 MB; the Metrics tab says "fullest instance N of 128 MB".
8. **An agent from before.** Put v0.1.18, the last release whose agent takes no figures, in `target/v0.1.18` (its three archives) and
   start srv_c with it (`WEFT_E2E_PROFILE=v0.1.18 more c 4096`). Set elder to more than the others have free and deploy: 536870912, and
   `$W projects get elder` says "production 512 MB: srv_c's agent is from before memory settings. Update it, then deploy". `more c 4096`
   puts this build's agent on the same data: nothing changes. Deploy: it has its figure.
9. **The hint is true.** nextapp at 256 and plain at 128, each asked 16 requests at a time at its own server's router, a thousand
   and more: all 200, and `oom_kill` in `memory.oom_control` (`memory.events` on cgroup v2) stays 0.

## Last run

- Date: 2026-12-29
- Flow: All nine, on a cloud session (cgroup v1, runc 1.3.4, `/dev/net/tun` opened first), four servers. 3: placed on srv_b and live
  within 50 s, all 199 requests at srv_a's router answered 200, the slowest in 8.3 s, held while tiny changed servers. 4: srv_d
  was up already, with 2432 of its 3072 MB free, so the figure was 2800 MB, refused where srv_b is the largest.
  It waited ("no server has that much free (the most is 2432 MB on srv_d): lower its memory, or connect a server"), and went live once
  1350 was set. 7: "fullest instance 103 of 128 MB". 9: nextapp answered 4,000 requests, plain 5,000, all 200; the busiest container
  of each used 106 of 256 and 28 of 128 MB at most, `oom_kill` 0. The router had started a second instance of each, held to the same figure
- 2026-12-29, step 4 alone with srv_a and srv_b as the steps before leave them, as plain processes: 1800 MB waited ("the most is
  200 MB on srv_a"), the web process answered as before, and the same deploy was live 2 s after 1350 was set
- Result: Pass. While the move of step 3 was not over, step 4's deploy said "it moves once the move under way is over", though no
  server had that much free (#2005)
