# 32. A build's output

On a branch of `acme/counter`, a build that prints, slowly, then fails, with a preview variable it prints:

```sh
$W projects create counter --repo acme/counter
cd $E/work/counter && git checkout -b noisy && cat > vercel.json <<'J'
{ "buildCommand": "echo 'npm warn deprecated left-pad@1.3.0'; for n in $(seq 1 40); do echo compiling page $n; sleep 0.1; done; echo connecting to $SECRET_URL; echo 'Error: the build ran out of pages' >&2; exit 1" }
J
git add -A && git commit -qm noisy && git push -q $E/git/acme/counter.git noisy && cd -
printf 'postgres://admin:hunter2@db/counter' | $W env set counter SECRET_URL --environment preview
$W logs counter --follow > follow.txt &      # while it builds
$W deploy counter --branch noisy && ready counter
ID=$($W deployments list counter --json | python3 -c "import sys,json; print(json.load(sys.stdin)[0]['id'])")
$W deployments logs counter $ID              # 49 lines: "$ npm install" and its output, "$ echo 'npm warn ...", every page,
                                             # "connecting to [redacted]", "Error: the build ran out of pages"
$W deployments logs counter $ID --lines 2    # the last two
$W deployments logs counter $ID --after <seq> --json   # what came after a line, and `next`
$W deployments logs counter rev_nothere      # "error: no deployment rev_nothere in this project", exit 5
```

Counted each second while it built, `follow.txt` had 11, 21, 31, 41, then 49 `build` lines: the stream follows a
build as it runs. `weft mcp`'s `tools/call` of `get_build_log` with `lines: 3` answered the last three, redacted;
its schema takes `name` and `id`, and `after` and `lines`. A second deploy of the branch left the first build's
log readable by its id. `hunter2` was in neither log, but it was in the failed deployment's `error` in
`$W deployments list counter --json`: the end of a failed build's output went to the control plane unredacted, as
did an app's that stopped before it listened. The agent now redacts why a job failed, and its own notes, as it
redacts their lines. Run again with that fix, with a branch `stops` whose Procfile is
`web: echo connecting to $SECRET_URL; exit 1`: both deployments failed, `noisy`'s error ending "connecting to
[redacted]", "Error: the build ran out of pages", and `stops`'s "the web process exited before listening on its
PORT:", "connecting to [redacted]"; `hunter2` was in neither. In the dashboard (signed in as `octocat`, a member),
"Build output" on `noisy`'s row read the same 49 lines, the newest in view and the start a scroll away, at 1280 and
390 px wide, the longest wrapping and nothing scrolling sideways.

## Last run

- Date: 2026-12-03
- Flow: A build's output: a noisy failing build on a branch of `acme/counter` followed live with `weft logs --follow` (its lines arriving a second at a time as it ran), read whole afterwards with `weft deployments logs` from its `$ npm install` on, its newest lines, after a line, as JSON, through the MCP tool `get_build_log` and on its row in the dashboard; a variable's value redacted there; an unknown deployment refused; an earlier build's log still there
- Result: Pass (decision 0053), after a fix: a failed deployment's `error` showed a variable's value
