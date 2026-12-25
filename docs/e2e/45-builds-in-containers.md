# 45. Builds in containers

```sh
tools/e2e/repos.sh && tools/e2e/up.sh && source tools/e2e/env.sh   # the agent says "builds run in containers, each command held to its limits"
$W projects create probe --repo acme/probe && $W deploy probe && ready probe
r probe.weft.localhost /index.txt          # what the build saw
$W deployments logs probe <its id>         # "$ npm install", "$ npm run build": the repository's words, never runc's
runc --root $WEFT_E2E/data-a/build-containers/state list   # empty: each command's container goes with it
```

`acme/probe` installs `left-pad` from npm, then its build looks for what it must not see and serves what it saw. On srv_a
(the agent as root): "built as uid 65534" in its checkout, `left-pad` installed through the server's proxy, "cannot read"
for `$WEFT_E2E/agent-token`, `/etc/weft/agent.env` (flow 41 left a real one on this machine) and `/etc/shadow`, nothing
of the agent's data but the folders leading to its own checkout, and 8 processes, all its own. Its checkout and
`node_modules` are nobody's afterwards, and its app ran as nobody. Restarted with `WEFT_BUILD_TIMEOUT_SECONDS=8`, a branch
whose build starts with `sleep 60 & sleep 60` failed after 9 s with "`npm run build` ran past its 8s time limit", and no
`sleep 60`, container, bundle or `/tmp` was left. The shop (flow 2) built and answered "shop v1 greeting=hello
path=/cart" from its container as before.

Then a second agent, srv_n, as `nobody` (`runuser -u nobody`, its token read by `sh` from a file only nobody may read,
never on a command line): "builds run in containers, isolated but held to no limits: the agent is not root". `probe2`, the
same repository with `PROBE_FILE` set to that token file, was placed on it (the most free memory): "built as uid 0", root
of its own user namespace, mapped to nobody, whose files its build left; and "cannot read" the token file, which nobody
itself reads. Its first deploy failed with "self-signed certificate in certificate chain": this sandbox's proxy CA lives in
`/root`, which nobody cannot read, so it was not shown to the build; with a copy nobody could read, it passed. A server's
agent reads its own CA files.

This closes flow 44's open point about builds: before, a build ran as the agent's own user, outside any
container, and could read the agent's token. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Builds in containers: `acme/probe`, whose build installs a package from npm and then tries to read the agent's token, `/etc/weft/agent.env`, `/etc/shadow` and the agent's data, deployed on an agent as root and on one as `nobody`; a build that never ends stopped at its limit; the shop built and serving as before
- Result: Pass (decision 0062), after a fix: runc in the foreground interleaved a build's output and errors by chance
