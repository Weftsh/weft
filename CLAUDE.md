# Weft Deploy

Weft Deploy (weft.sh) is a Vercel-simple app platform on servers people bring: any Linux box over SSH, storage in their own S3.
Sign in with GitHub, connect a server, pick a repo, get a URL; every branch gets a protected preview; idle apps
freeze so one server holds many. Open code, source-available under FSL-1.1-ALv2; the hosted version runs only the control plane. The
product spec is the PRD ("App Platform PRD"); where this file and the code disagree with it, say so and ask.

This repo is held to the gates below from the first commit. No change, by an agent or a person, merges unless
every gate is green.

## Working here

```sh
cargo xtask gates          # every gate on every crate: green here means green in CI
cargo xtask affected       # the gates on what changed since origin/main, as CI runs them: the quick loop
cargo xtask check          # static checks only, no compiling (seconds): architecture, file sizes, crate map, secrets, the Rust rule pack
cargo xtask plan --base origin/main   # which of CI's legs a change starts, as ci.yml asks it (decision 0215)
cargo xtask pre-commit     # formatting, static checks, clippy, and the web lint when a web file is staged: what the git hook runs
cargo xtask map --write    # rewrite the crate map below from Cargo.toml descriptions and architecture.json
cargo run -p weft-cli -- reference > skills/weft/reference.md   # after changing an operation: a test holds it
WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript   # after changing an operation: web/sdk's list of them, held by a test
WEFT_WRITE=1 cargo nextest run -p weft-contracts openapi   # after changing an operation or what one answers: docs/openapi.json, held by a test
WEFT_WRITE=1 cargo nextest run -p weft-contracts site_marketplace   # after changing the marketplace catalog: web/site's held JSON for /marketplace
cargo xtask specs          # TLC on every TLA+ model in specs/tla (needs Java 11+)
cargo xtask coverage       # each gated crate's own tests measured against its layer's floor; name crates to measure only them
cargo xtask mutants        # the domain's mutation score, held to 70% (hours: `--shard k/n` runs a part; decision 0114)
cargo xtask fuzz           # every fuzz target under cargo-fuzz, 5 minutes each (`--time s`, or name targets; decision 0117)
cargo xtask semgrep        # Weft's Semgrep rules against their fixtures, then every file (decision 0119; the gates read only what changed)
tools/upgrade-test.sh <ref>...   # older releases, oldest first, upgraded to this tree with every app serving (decision 0116)
tools/load-test.sh         # the PRD's targets on release binaries: router overhead, a wake storm, agent memory (decision 0118)
tools/cost-test.sh         # the control plane and its Postgres, priced for each of forty busy servers, under the PRD's $0.25 a month (decision 0162)
cargo xtask build-time --base <commit>   # this tree and the base built clean, one after the other: more than a tenth slower needs a maintainer's sign-off (decision 0163)
tools/zap-scan.sh          # ZAP on the API, the dashboard and what the router serves; medium risk or more fails it (decision 0120)
tools/chaos-test.sh        # the control plane down, the bucket out of reach, a partition and a reboot, every app serving (decision 0121)
tools/timed-test.sh build && sudo tools/timed-test.sh ssh-install   # on a fresh server: installed over SSH in under 2 minutes, `first-live` a Next.js app live in under 5 and a change in under 3 more, `self-host` a first deploy in under 10 (decision 0123)
tools/vm-test.sh build && tools/vm-test.sh ubuntu-24.04   # a fresh VM of a supported system (ubuntu-26.04, debian-13): SSH install to wake (decision 0124)
tools/conformance-test.sh   # every folder with a vercel.json in tools/conformance/sources.tsv deployed with no edits, held to deployed.txt (`--part k/n`; decision 0131)
WEFT_OPENSSH_USER=root WEFT_OPENSSH_PASSWORD="$(cat password-file)" cargo nextest run -p weft-adapter-ssh --features openssh --test-threads 1 openssh   # a port's contract against its real vendor (decision 0125; .github/workflows/vendors.yml)
cargo nextest run -p weft-domain    # one crate's tests
INSTA_UPDATE=always cargo nextest run -p weft-features snapshots   # after changing what the CLI prints or the API answers: rewrite their snapshots, then read the diff (decision 0122)
cargo nextest run -p weft-features --no-capture   # the Cucumber features in specs/features, step by step
WEFT_FEATURE=replicas cargo nextest run -p weft-features --no-capture   # only the features whose file name holds it
git config core.hooksPath .githooks # once per clone: `cargo xtask pre-commit` before each commit, no push to a red main
tools/pin-actions.sh       # each action the workflows use at its newest release's commit, as they must name it (decision 0215)
tools/ci-wait.sh           # after every push to main: waits for its CI run; when red, says what failed and exits 1
WEFT_TOKEN=$(openssl rand -hex 32) cargo run -p weft-control-plane   # the API on 127.0.0.1:4700, data in memory
WEFT_DATABASE_URL=postgres://weft@127.0.0.1/weft WEFT_SECRET_KEY=$(openssl rand -hex 32) ...   # data in Postgres
cargo run -p weft-cli -- projects list         # the CLI against it (needs the same WEFT_TOKEN)
WEFT_CONTROL_PLANE=http://127.0.0.1:4700 WEFT_SERVER_ID=srv_dev WEFT_AGENT_TOKEN=... WEFT_DATA_DIR=/tmp/weft \
  cargo run -p weft-agent                      # an agent that claims and runs builds (WEFT_GIT_BASE=file://... for local repos)
WEFT_DATA_DIR=/tmp/weft cargo run -p weft-router   # serves the agent's builds on 127.0.0.1:8080 (send a Host header)
pnpm --dir web install && pnpm --dir web/site dev    # weft.sh, the marketing site, on localhost:4321 (web/site/README.md)
pnpm --dir web/dashboard build && WEFT_DASHBOARD_DIR=web/dashboard/out WEFT_TOKEN=... cargo run -p weft-control-plane   # the dashboard at 127.0.0.1:4700
pnpm --dir web/dashboard test   # its features in Chrome against the real control plane (after the build and `cargo build -p weft-control-plane`)
pnpm --dir web/app-sdk test && pnpm --dir web/app-sdk typecheck   # @weft/app, the SDK an app imports (decision 0105)
pnpm --dir web run lint    # ESLint, Prettier and Unslop's TS packs on every web package; `run format` writes Prettier's layout (decisions 0128, 0129)
```

Tools: Rust (rustup installs the version pinned in `rust-toolchain.toml`), `cargo-nextest`, `cargo-deny`, `cargo-machete` (decision 0126), `cargo-llvm-cov` and
the toolchain's `llvm-tools` (`rustup component add llvm-tools`) for coverage (decision 0113), `cargo-mutants` for the
domain's mutation score (decision 0114), `cargo-fuzz` and the nightly toolchain `xtask/src/fuzz.rs` pins for fuzzing
(decision 0117), ast-grep at the release `.unslop/requirements.txt` pins for the Rust rule pack (`pip install -r
.unslop/requirements.txt` in a virtualenv, its `bin` on `PATH`; decision 0130), Semgrep at the release `.semgrep/requirements.txt` pins (`python3 -m venv ~/.cache/weft-semgrep &&
~/.cache/weft-semgrep/bin/pip install -r .semgrep/requirements.txt`, where the gates find it whether or not that folder's `bin` is on `PATH`, as CI does; decision 0119), docker for ZAP's image in `tools/zap-scan.sh` (decision 0120), moto's server for `tools/chaos-test.sh` (`pip install 'moto[server]'`, decision 0121), QEMU (`qemu-system-x86`, or `qemu-system-arm` and `qemu-efi-aarch64` on arm64, and `qemu-utils`) and the musl target for `tools/vm-test.sh` (decision 0124), Java 11+ for TLC,
and Postgres (`initdb`, `pg_ctl`) for `weft-adapter-postgres`'s tests: `cargo xtask` starts a throwaway server
for them on its own (decision 0004), and runc for `weft-adapter-runc`'s, which make real containers and so run as
root: under `sudo -n` when the gates are not root (decision 0047), with nftables (`nft`) for the test that closes an
app's port (decision 0076), pasta (`passt`) for an image app's network (decision 0077), and CRIU for its snapshot tests (Ubuntu's own package
from 26.04, CRIU's PPA on 24.04; left out where root lacks the capabilities CRIU needs, decision 0052), and gVisor's
`runsc` for its tests under gVisor (`with_runsc::`, gVisor's own repository's: Ubuntu 26.04's crashes; left out where it is missing, decision 0107), and
`sshd` (`openssh-server`) and `ip netns` for the test that a server Weft makes is locked down (decision 0108). `weft-features` runs a build output's function host under Node 18 or
later (every CI runner has it). The web packages (`web/site`, `web/dashboard`) need Node (pinned in `web/.node-version`),
pnpm (`corepack enable`; the version is pinned in `web/package.json`) and Google Chrome (`CHROME_PATH`). A local
`gates` run skips a gate or crate whose tool is missing and says so; CI never skips.

## Rules for agents working here

These come first because they are how the repo learns. Follow them without being asked.

### Said twice, written down

If the maintainer has to tell you something a second time (a preference, a correction, a way of working, a
thing not to do), that is a missing rule. In the same turn, before carrying on, write it into this file: under
"Standing instructions" below, or in the section it belongs to. Commit it with the work. Do not wait to be
asked, and do not ask whether to. If you are not sure it was said before, write it down anyway; a rule
nobody needed costs one line.

### Stuck, then solved: write it down

When something blocks you for more than two attempts (a build or link error, a flaky test, a tool that
misbehaves, a sandbox or network quirk, a confusing API) and you find the way through, record it before
moving on: one line under "Known fixes" below, symptom then fix. If it takes more than a line, write
`docs/solutions/<short-slug>.md` (what you saw, why it happened, what fixed it, how to check) and link it from
that line. When you get stuck, search "Known fixes" and `docs/solutions/` first. A fix that is not written
down gets paid for again.

### Standing instructions

- Work goes up as a pull request, its review comes first, and you merge it yourself once the review has passed, its CI is
  green on its newest commit and what it changes was used by hand ("From a feature to main", steps 7 to 11). Never merge
  on a red or unfinished run. ("Put up the PRs and get reviews first", "Anything passed let's get it merged", "You can
  only merge with green CI", said 21 and 22 December 2026; until then green work landed without a review.)
- CI is optimised for speed and the fewest minutes while keeping the bar high: heavy caching, and only what
  a change affects runs (see "CI budget"). CI confirms what the local gates already proved; it should never
  be where a failure is first found. (Said twice, 2 December 2026.)
- When CI fails on a push, it is fixed before anything else. After every push to `main`, run `tools/ci-wait.sh`
  before starting the next thing: it waits for the push's run (or the run that took it over when a later push
  cancelled it) and, when it is red, prints the failed step and the lines of the log that say why. Fix it in the
  same session, starting with a test that fails for its reason, or revert the change; never call a failure a
  flake without finding its cause (`852f24c` is how: a race the run found, a test that failed for it, then the
  fix). Nothing else lands on a red `main`: `.githooks/pre-push` refuses a push to it until the one that fixes or
  reverts it, which says so with `WEFT_FIXES_MAIN=1`. A failure of GitHub's own (a runner lost, a download
  refused) is re-run, with the command the script prints, not pushed past. (Said 4 December 2026.)
- Every red run on the Actions page counts as CI failing, whatever workflow it is: a heavy suite started by hand
  (`heavy.yml`, `pebble.yml`) that goes red is fixed and run again until it is green before anything else starts,
  as a red `main` is. A suite is tried to green first as the runner will run it (a fresh machine, root through
  its sudo, its artifact upload), so that GitHub's runner is not where it first fails; and the maintainer is told
  of every red run, what it found and the run that is green again. (Said twice, 4 and 8 December 2026.)
- Asked whether CI is red, answer from the Actions list itself, every workflow, since the maintainer last looked:
  each red run with its cause and the green run after it, and what is still running; a red run a person meets
  unexplained reads as one nobody watched. Tell them of a red run as soon as it is found, not only once it is
  green again. (Asked three times, 4 to 8 December 2026.) A heavy suite started by hand is watched to its end as a
  push's run is (a background wait on its run id), and a red attempt is told to the maintainer in the turn it is
  found, before it is re-run; a re-run that goes green does not make the red attempt something to mention later,
  and a fix to a heavy suite is run on the runner before it is called done. (A red conformance attempt was re-run
  and fixed but not told, 8 December 2026.)
- Build in small, complete commits: each one passes the gates and leaves the docs true.
- Push early and often: every green commit goes to the work branch and `main` straight away. Cut a step into
  commits small enough that no work sits uncommitted for long; a step that touches every layer lands layer
  by layer, each commit green. Commit each piece the moment its gates pass; never hold finished pieces back to
  land a feature as one commit, and never leave work uncommitted while starting the next thing. (Said 2 and 3
  December 2026.)
- A team is one customer, a person or an organisation, and owns its servers, cloud accounts, projects, members
  and tokens; nothing is shared between teams, and no server runs another team's app (decision 0041). The PRD
  calls it a team, as Vercel does; the maintainer thinks of it as an organisation. Say it in those words when
  asked, and keep every screen and message true to it. (Asked twice, 2 and 3 December 2026.)
- When the maintainer asks whether something exists (the dashboard, a flow), show it: screenshots at desktop
  and phone widths, or the command and its output, with where to open it; a description alone did not land.
  (Asked twice, 2 and 3 December 2026.)
- Every pixel of the dashboard earns its keep: each thing on a screen is there for a reason a person sees at a
  glance, and anything without one goes. Be creative, but the UX stays dead simple. (Said 3 December 2026.)
- A new feature with something to look at passes a design review before it merges, a marketing page above all: no
  generic, machine-made page goes up (`REVIEW.md`, "Design review"). ("We probably need a design review as well for new
  features so we don't end up with boring AI slop for new marketing pages", said 22 December 2026.)
- Every feature is tested by hand, end to end, before it is called done: the real binaries (control plane,
  agent, router, CLI, MCP) wired together as a user or agent meets them, through the whole flow the feature is
  part of, not only the piece that changed. Say in the commit message what was run and what it showed. The
  core flows and how to run them are `docs/e2e.md`; a change to one of them runs that flow again and updates
  its "Last run" line. A change to what exists walks the same flows on `main` and on the change and compares the
  two, so that nobody loses something the app did for them. A new feature is walked in full before it goes out, and a
  merge to `main` is already out on the hosted version: it deploys. (Said 2, 21 and 22 December 2026.)
- A change to the pipeline (CI, deploy, release, the gates) leaves it as fast as it was, or far faster; never slower
  for a safeguard while another way is untried. Time it on GitHub before and after, and give both numbers.
  ("If you're changing the pipeline at all I expect it to stay fast or get 20x faster", said 21 December 2026.)
- A PRD feature built with other technology than the PRD names (runc for containerd, HTTPS calls for a
  WebSocket, Node for workerd) is done once a decision records why and the feature works as the PRD promises it.
  What counts is what a user can do: a feature that is missing, does not work, or does less than the PRD
  promises is a gap, and a gap is built or turned on, never left standing as a recorded difference. (Said 5
  December 2026.)
- When gaps remain, build every one of them, layer after layer, without stopping to ask whether to go on; a
  question goes to the maintainer only when the work cannot go on without their answer, and the work that does
  not depend on it carries on meanwhile. ("So we need lots here!", said 5 and 6 December 2026.)
- UI changes: capture desktop (`1280px`) and mobile (`375px`) screenshots before opening a PR. Design-system
  buttons, no `web/site/api/*`, SCHEMA_HINT parity, `json-as-unwrap-or`, MCP error-code asserts, and Playwright
  guardrails are held by gates (`xtask` `web_rules` / `site_buttons` / `tools_proxy` / `tools_schema` /
  `mcp_hop`, ast-grep, `specs/features/*/guardrails.feature`) — do not restate them here.
- Every new static gate or Semgrep rule must include a verbatim negative regression test/fixture matching
  the exact failing syntax from the triggering PR/incident (use synthetic non-sensitive values for leak
  gates), plus adversarial parser-boundary tests (see `REVIEW.md`).
- Never assume `RoutingTable.addresses` or the router's `points_here()` always match a server's own direct
  IP. Any routing, DNS, or TLS change must preserve and test both: (a) non-edge servers in an edge-enabled
  team, whose public names resolve to the team's edge address rather than that server's IP (decision 0086);
  and (b) Cloudflare-proxied custom domains, whose public DNS resolves to Cloudflare anycast IPs rather than
  the origin (decision 0102). Parking those hosts in `waiting_dns` breaks issuance and renewals. Held by
  `bins/router/src/tls_dns_tests.rs` and `bins/control-plane/src/http/edge_tests.rs`.
- In-flight review invariants that are not yet fully gated: see `REVIEW.md`. Encode as `xtask` gates or
  `weft-testkit` contracts when the surface lands on `main`; never leave a duplicate prose rule beside a check.

### Known fixes

- Optional JSON request fields that used `.and_then(Value::as_str).unwrap_or("…")` (vps-size `database`,
  nextjs-dockerfile `package_manager`) accepted `123`/`null` as the default: match `object.get(...)`
  directly (`None` / `Some(Value::String)` / `_`), held by unit tests and `json-as-unwrap-or`.
- `weft-adapter-buildah` prune tests pull Alpine: unauthenticated `docker.io` hits Hub rate limits here —
  use `public.ecr.aws/docker/library/alpine:3.20` (ECR's Hub mirror) as the base.
- CRIU `check` succeeds in this sandbox but `runc checkpoint` fails (`netlink: Invalid argument` dumping
  namespaces): hide `/usr/sbin/criu` so `cargo xtask` skips `snapshot::with_criu::` locally; CI still runs them.
- Semgrep `astro-set-html` / `astro-jsonld-stringify` also match comment text that quotes `set:html=…`: keep
  those literals out of comments; put `nosemgrep` on the tag line alone (JsonLd.astro).
- The site CLI subcommand gate only reads backtick / `$ weft` / `> weft` invocations with lowercase `weft`;
  capitalized product copy (`Weft hosted`) is ignored so marketing prose does not false-positive.
- v0.1.8 pasta upgrade orphaned live apps (`pkill -x pasta` under containers, then `Either` fell back to
  `ProcessRuntime` and ran `docker-entrypoint.sh` on the host): never bare-kill pasta; restart each container
  whose `/proc/<pid>/exe` is `(deleted)`; refuse image specs under `ProcessRuntime`; wait for weft-runtime
  instead of silent fallback when containers already exist (decision 0207).
- Apt package-install tests that ran through `pasta_keeps_tcp_alive` tried a real `dpkg` or needed ambient pasta:
  cut the step before that call (keepalive and AppArmor are held by their own tests).
- A live process named `pasta` made by copying `/bin/sleep` exited at once on Ubuntu 26.04 CI: sleep is rust
  coreutils' multicall binary, which leaves when argv[0] is not an applet. Copy bash/sh and `while :; do sleep`.
- Astro scoped `<style>` selectors never matched JS-built nodes on weft.sh tools (empty `<ul>` + `.side li`, then
  `.vj-note` / `li.empty`): Astro stamps `data-astro-cid-*` only on the file's static template. Wrap dynamic parts in
  `:global(...)`. `cargo xtask check` refuses scoped tag/class/id selectors absent from that template.
- `https://weft.sh/r/<code>` returned 404 (then empty 200) in production while local site tests passed: weft.sh is
  Caddy, not Netlify, so `web/site/public/_redirects` is never read, and a Caddy `redir /?ref=…` inside `handle`
  is a path matcher (empty 200) — use `redir * /?ref={re.ref.1} 302` in `.github/deploy/Caddyfile`; local
  `web/site/tests/serve.mjs` parses that file; deploy's `verify-live.sh` asserts HTTP 302 + Location.
- `weft link` (no project name) failed in this cloud sandbox with "`https://x-access-token:…@github.com/…` is not a
  GitHub repository": git's `url.*.insteadOf` makes `git remote get-url` print a token URL, and `github_repo` only
  stripped the bare host. It reads `remote.origin.url` from config (the URL as stored), and still parses a userinfo
  HTTPS remote if one is configured that way. A features scenario that links from the checkout's remote fails with
  empty stdout and that stderr when the parser is wrong.
- A router test (`a_request_let_go_as_the_app_wakes_finds_the_replica_another_is_reading`) kept the old replica: an
  in-place `std::fs::write` of the same length left mtime unchanged on this filesystem, so `Watched` never re-read.
  The stamp includes the inode (rename always changes it, as the agent writes), and the race test writes through
  `whole::write`.
- `fsl.software` is unreachable from the cloud sandbox: the FSL-1.1-ALv2 text comes from the npm package
  `spdx-license-list` (`licenses/FSL-1.1-ALv2.json`), which is how `LICENSE.md` was made.
- cargo-deny 0.22 takes `--config` before the subcommand: `cargo deny --config .unslop/deny.toml check`.
  `check --config` (in older docs) fails with "unexpected argument".
- The unused-dependencies gate said "cargo-machete is not installed" where `cargo machete --version` worked: cargo-machete
  reads itself as a cargo subcommand only where `CARGO_PKG_NAME` is unset, and `cargo xtask` (a `cargo run`) sets it for
  every process xtask starts, so `machete` and `--version` were read as folders to search. xtask removes the variable.
- In the cloud sandbox, copying downloaded tool binaries into `~/.cargo/bin` is refused by the permission
  checker. `cargo install --locked cargo-nextest cargo-deny` works (about five minutes; run it in the
  background).
- TLC says "Could not find declaration or definition of symbol '<='": the module needs `EXTENDS Naturals`.
- Pushing a commit GitHub already has (say, creating `main` at a commit first pushed on another branch) starts
  no CI run: the `paths` filter sees no changed files. The next push with changes runs normally.
- `serde_json::Map` iterates keys in sorted order (the `preserve_order` feature is off), so never rely on the
  order of keys in a JSON object. In `vercel.json`, order only matters inside arrays, and redirects and
  rewrites are separate lists in `DeploySpec` for that reason.
- nextest cannot run a `harness = false` test binary (it lists tests through libtest's protocol), and a
  separate `cargo run` of a Cucumber binary rebuilds in another profile. Run Cucumber inside one ordinary
  `#[test]` with `.with_default_cli()` (so it ignores the test harness's arguments) and assert on
  `writer::Stats::execution_has_failed()`: see `crates/features/src/lib.rs`.
- A CI run that should take 40s takes over two minutes with "No cache found": the compiler version is part
  of the cache key, and GitHub rolls runner images out gradually, so runners alternated between Rust 1.100.0
  and 1.100.1 and every switch missed the cache. The toolchain is pinned in `rust-toolchain.toml` and cached
  in CI for that reason. Bump it deliberately, in a commit of its own.
- A build command that hits its time limit keeps running: killing `sh` leaves the commands it started alive
  and holding the output pipes. Start each command in its own process group (`CommandExt::process_group(0)`)
  and kill the group (`kill -KILL -- -<pgid>`; `killpg` would need `unsafe`). See `weft-adapter-process`.
- `cargo xtask gates 2>&1 | grep ... && git commit` commits even when a gate fails: a pipeline's exit status
  is its last command's (grep found lines). Run the gates unpiped before committing, or `set -o pipefail`
  first. This let one red commit reach `main` (fixed in the next commit).
- A build log's lines came out of order now and then: output and errors were two pipes read by two threads.
  The runner now starts the shell with `exec 2>&1`, so both share one pipe in the order they were written.
- The cloud sandbox's GitHub proxy refuses repository settings (default branch, Actions settings). Ask the
  maintainer to change them.
- sqlx 0.9 refuses a query built at run time ("dynamic SQL strings should be audited", `SqlSafeStr` not
  implemented for `&String`). Keep queries literal: shared column lists are a `columns!()` macro joined with
  `concat!`. Wrap a string in `sqlx::AssertSqlSafe` only when nothing from outside can reach it, and say so.
- The marketing site's gate failed on CI with Lighthouse performance 89 on a page that scores 100 everywhere
  else: one run's score swings by ten points on a shared runner. The gate judges the median of up to three
  runs per page (`web/site/tests/lighthouse.mjs`), as Lighthouse advises; the bars did not move.
- In the cloud sandbox, `curl --resolve some.host:443:127.0.0.1 https://some.host/` fails with "Connection
  reset by peer" before any TLS: curl sends a name outside `no_proxy` through the sandbox's HTTPS proxy, which
  ignores `--resolve`. Add `--noproxy '*'` to reach a local server by a made-up name.
- After `cargo nextest run -p weft-features`, hundreds of `python3 server.py` processes were still running: the
  agent's socket listener, a thread that blocks in `accept` for the life of the process, held `Arc<Apps>`, so
  the runtime that stops apps when dropped never was. It holds a `Weak` now. A thread that lives as long as
  the process holds nothing whose `Drop` does work. `pgrep -f server.py` after a run should find nothing.
- A features run still left one `python3 server.py` behind, from its last scenario: that scenario's agent ran on a
  thread of its own (`held::running`), which was still dropping the runtime that stops its apps when the process
  ended. `Running` now waits, 15 s at most, for its thread when it is dropped. And after `N minutes pass`, agents in
  held claims look N minutes quiet (offline) until they call again: the step has the pool's servers call in. A
  features run at a load of 67 then failed its last check, a `weft-features-agent-*` folder holding only `apps.json`:
  an agent slower to stop than those 15 s finished its pass and kept `apps.json`, which made its removed folder again.
  Past the 15 s, the folder goes once that agent has stopped, and the run waits for such agents, 2 minutes at most,
  before it looks for folders left (`steps/late.rs`).
- `/tmp` held about 200 `weft-features-agent-*` folders per features run (15 GB over a session): each scenario's router
  load report was a `tokio::spawn` loop on the run's one runtime that nothing stopped, so it wrote `load.json` into its
  folder after the scenario removed it, which made the folder again. A world's `running` agent did the same, dropped
  after the folder. A server's own loops are now held by its folder (`steps/server_data.rs`), stopped before it goes,
  and the run fails if any agent folder of its own is left.
- A second agent started by hand failed every build with `sh: 1: npm: Permission denied`, and another said "path must be
  shorter than SUN_LEN": a build runs as `nobody` in its container, which an agent started under `umask 077` left
  unable to read its own checkout; and the agent's socket path, in its data directory, is held to 108 bytes. Start a
  hand-run agent under `umask 022` (as systemd does, `tools/e2e/up.sh`) with a short data directory in `/tmp`. An
  agent sent SIGTERM finishes the claim it holds first: wait for its pid to go before starting the next, or the old
  one builds the next deploy.
- Postgres will not run as root, and the `postgres` user cannot reach the session's scratchpad. The xtask
  launcher runs `initdb` and `pg_ctl` through `runuser -u postgres` when it is root, in a directory under the
  system temp dir that it hands to `postgres`.
- A test waiting for `ProcessRuntime` processes to be gone never saw them go: `alive()` scans `/proc` for the
  runtime's mark, and nextest runs other tests at the same time with the same process id. Give each test its
  own id. A process the test itself started stays a zombie once killed (nobody reaps it): wait for
  `!ours(pid, id)`, not for `/proc/<pid>` to disappear.
- A push to `main` showed no CI run for its commit: on 2 December 2026 GitHub was slow, and the runs of two
  pushes appeared about 25 minutes late, then passed. Wait half an hour before deciding a run is missing
  (`tools/ci-wait.sh` waits that long, then prints the command below). If it never comes, start the workflow by
  hand on `main`, which runs every gate:
  `gh api -X POST repos/Weftsh/weft/actions/workflows/ci.yml/dispatches -f ref=main`. A run started by hand
  while the push's own run is still on its way is cancelled by it (`concurrency`), which is fine.
- `if let Some(x) = mutex.lock().remove(..) { mutex.lock()… }` hangs: the scrutinee's guard lives to the end
  of the `if let` block. Take the value out first (`let x = mutex.lock().remove(..);`), then match on it. The Rust
  rule pack's `lock-taken-twice` finds it (decision 0130).
- The e2e stack would not start ("could not open file global/pg_filenode.map", then "Address already in use"
  on :55432): `/tmp/weft-e2e-pg` had been removed while its Postgres ran, which kept the port with no files.
  Start from nothing with `tools/e2e/down.sh --wipe`, which stops Postgres before removing both folders. Removing
  only `/tmp/weft-e2e` keeps Postgres's data but makes a new `WEFT_SECRET_KEY`, so sealed variables stop opening.
- A dashboard tab whose code and data were both already in the browser still took 350 ms to draw: React keeps a
  Suspense fallback on screen for at least 300 ms once it shows one, and `next/dynamic` suspends even for code
  already loaded. Load a page's parts with `later` (`web/dashboard/src/later.tsx`), which draws code it has at once.
  A step that takes about 300 ms more than its requests explain points here.
- The delegation test failed on CI only (`memory.max` read `max` after `systemctl restart` of the agent's unit): the
  containers a restart of a delegated unit leaves running, in cgroups beside `agent`, come out of it with no limits. The runtime keeps each container's last limits (`crates/adapters/runc/src/held_to.rs`) and
  sets them again as it takes the container over. Found by having the test print the cgroup's files when it fails.
- A fork bomb test passed here (cgroup v1) and never finished on GitHub's runners (cgroup v2), twice: v2 counts
  each process's kernel memory, so a preview's 256 MB ran out before its 256 processes and every fork near it
  crawled (224 processes in 20 s). Hold a test of one limit to that limit alone, with the others to spare, and
  have a container test that waits say what the cgroup held (`pids.current`, `memory.current`) when it fails.
- A scenario's router answered "No app is deployed at shop.weft.test" for a request bound for its own app,
  on CI only: the agent chose the app's port by binding port 0 and letting it go, another scenario's router
  (which binds port 0 too) took it first, the health check took that router for the app, and requests went
  to it. Apps' ports now come from outside the kernel's ephemeral range, chosen at random
  (`bins/agent/src/app_ports.rs`). A 404 or a wrong answer that names another app points here.
- A jobs scenario's delivery was answered (200, or the 500 it asked for) while its own app was sent nothing (`calls: []`),
  about once in 150 runs under load: two agents on one machine picked the same free app port at once, the second app
  could not listen, and the second agent's health check, a bare TCP connect, was answered by the first agent's app.
  An app now counts as serving only on a socket its own processes hold (`bins/agent/src/listener.rs`, by
  `Runtime::pids`), and otherwise goes on another port. Found by running the scenario in a loop beside CPU burners
  with each app's answer naming its own folder: the folder that answered was another scenario's.
- pasta would not join an image app's container started by a root agent ("Couldn't open user namespace ...: Permission
  denied", then "Couldn't switch to pasta namespaces", then "Couldn't enter user namespace"): pasta started as root
  drops to another user, losing every capability, before it joins anything, so it can join only namespaces that user
  owns, and runc as root makes root's. And `unshare --user --net` run by the installed agent (not root) is given no
  capabilities on Ubuntu from 24.04 (`apparmor_restrict_unprivileged_userns`), so it makes no network. pasta, run as
  the app's user, now makes the namespaces itself (its AppArmor profile allows it) and runs a holder in them that runc
  joins (`crates/adapters/runc/src/network.rs`). runc then said "error setting rlimit type 7: operation not
  permitted": it sets the limit from outside, which takes `CAP_SYS_RESOURCE` (this sandbox's root lacks it) for a
  namespace root does not own; the app inherits the limit instead. On CI (26.04) pasta said "Couldn't open PID file
  /tmp/...: Permission denied" for a file the agent made for it: 26.04's pasta opens it as root before it drops
  (24.04's after), and Ubuntu forbids root to open another user's file in `/tmp` (`fs.protected_regular = 2`); its
  AppArmor profile lets it write only under `/tmp`, and resolves `/proc/self/fd/N` to the real path. It keeps no pid
  file now: pasta is the agent's child, and the holder is found as its child. To try a newer pasta here, link its
  binary from the package as `/usr/sbin/pasta` (found first on the agent's `PATH`) and `sysctl -w fs.protected_regular=2`;
  this sandbox has no AppArmor, so what a profile refuses shows only on CI. Then, on CI only, pasta said "Failed to start
  command or shell: Permission denied" for the holder, `sleep`: its profile runs only `/{usr/,}bin/**`, judged by where a
  link leads, and 26.04's coreutils are Rust's, links into `/usr/lib/cargo/bin/coreutils`. The holder is started through
  `sh` (dash, a file in `/usr/bin`), which then runs unconfined; a test holds the holder's first program to the profile.
- Idle TCP with `SO_KEEPALIVE` inside a Weft container dropped with `ETIMEDOUT` at `delay + ~10s` on Ubuntu 24.04
  (`keepAlive: 5000` → ~15.6 s): 24.04's pasta (`0.0~git20240220`) treated keep-alive probes as duplicate ACKs
  (passt 2024_11_21 / decision 0202). Install and `weft-runtime` on start (agent rollout) replace it with Ubuntu
  26.04's `passt` and end old pasta processes so apps restart with the new binary.
- On Ubuntu 24.04 the VM test's agent ran apps as plain processes and its runtime service restarted over and over:
  pasta said "Couldn't write to /proc/self/uid_map: Operation not permitted". 24.04's `passt` ships an AppArmor profile
  for `passt` but none for `pasta`, and 24.04 gives a user namespace no capabilities unless a profile allows its program
  to make one (`kernel.apparmor_restrict_unprivileged_userns`); 26.04's `passt` has one, and Debian does not restrict.
  The install gives pasta the profile Ubuntu gives runc where none attaches to it (decision 0166). This sandbox has no
  AppArmor: a fix to it shows only in the VM test (`tools/vm-test.sh ubuntu-24.04`). Root's pasta cannot join a network
  namespace root made, even with `--runas 0`: pasta makes the namespaces, as the container's user.
- An app in a network of its own that listens on `127.0.0.1` answered the router with a reset on CI (26.04) and was
  reached here (24.04): pasta from 2024 on hands a connection from the server's loopback to the network's own address
  unless given `--host-lo-to-ns-lo`, which 24.04's pasta does not know (it always hands it to the loopback). The agent
  gives the option where pasta takes it (`crates/adapters/runc/src/network.rs`). What a newer pasta does was read from
  its manual, `pasta.1` in Ubuntu 26.04's package from `archive.ubuntu.com`, unpacked and not run. The VM test on Debian
  13 then had the same resets: its pasta (0.0~git20250503) knows the option, but writes `--help` and leaves with
  `_exit`, unflushed, so through a pipe its help is cut short before it. Ask a program whether it takes an option by how
  `<program> <option> --version` ends, never by its help. Debian's own pasta is Ubuntu 25.10's (questing): its package
  and source (`.orig.tar.xz`) come from `archive.ubuntu.com`, to unpack and read, never run.
- In the cloud sandbox, downloading a third-party server and running it (MinIO, workerd) is refused by the
  permission checker, twice each. Do not retry: use a stand-in (moto, `tools/e2e/*.mjs`) or ask the maintainer.
- `cargo xtask check` refuses `std::net` in the domain, ports, application and contracts, even for a plain
  address type: use `core::net::IpAddr`, which is the same type with no sockets behind it.
- A test passed here and failed on every CI run (`left: Some(::1)`, `right: Some(127.0.0.1)`): `localhost` is
  127.0.0.1 in the sandbox and `::1` first on GitHub's runners. Hold a test that resolves `localhost` to "a loopback
  address", or use `127.0.0.1`. It stayed red for three pushes because nobody looked: after each push to `main`,
  `tools/ci-wait.sh` waits for its run before the next thing starts, and `.githooks/pre-push` refuses new work on
  a red `main` (see "Standing instructions").
- `towards("http://weft.invalid")` returned `Some(..)` here while CI gets `None`: this cloud sandbox's DNS answers
  every name (including `.invalid`). Hold "does not resolve" to a host getaddrinfo rejects everywhere (a space in
  the name), not to `.invalid` alone.
- CRIU would not checkpoint or restore a runc container: "Can't lookup mount" for the app's output, then
  "mount-v2" remount errors on restore, then "mntns-compat-mode only valid on restore"; and on a real server, after
  a restore, every runc command said "no cgroup mount found in mountinfo" (the restore had taken away the server's
  `/sys/fs/cgroup`, through mounts systemd shares; CI never shows it): see
  [`docs/solutions/criu-and-runc.md`](docs/solutions/criu-and-runc.md). In this cloud sandbox it also says
  "Can't get rlimit: Operation not permitted" for any app not running as root: its root lacks `CAP_SYS_RESOURCE`,
  which nothing here can give it.
- A dashboard scenario's project read "Not in production yet" after its Given built two deployments, but only in the
  whole run: every scenario's apps go to the one test server, `srv_browser`, 512 MB a production, and the run had
  filled it, so new productions waited for room. It claims with room for the whole run (`MEMORY_MB` in
  `web/dashboard/tests/steps/fixtures.ts`); raise it there when the run outgrows it.
- A race test passed with the lock it guards taken out: its `tokio::spawn`s sat in a lazy `.map(..)` awaited one by
  one, so each task started only after the last had finished. Collect the handles (`let tasks: Vec<_> = ...collect()`)
  before awaiting any, and see a race test fail with its lock removed before trusting it. Three in
  `weft-adapter-postgres` had this; all three now fail without their locks.
- A Postgres contract test flaked under load (`hands_out_again_a_delivery_whose_lease_ran_out`: "delivering", not
  "dead"): a refused report returned with its transaction dropped, and sqlx only queues a dropped transaction's
  `ROLLBACK` for a task to send later, so the row stayed locked and the next claim's `SKIP LOCKED` passed it by.
  Roll back explicitly (`tx.rollback().await`) before returning an error from a transaction that locked rows
  something else skips. Test it on one thread, asking from another (`free_to_lock` in the adapter's `tests.rs`).
- A hand run's `cp.pid` landed in the repo root and was committed: in `(cd dir && cmd & echo $! > cp.pid)`, `&` sends
  `cd dir && cmd` to a subshell as one list, so the `cd` never reaches the `echo`. Give a pid file an absolute path,
  and read `git status` before `git add -A`. In `cd dir && (exec cmd) & echo $!`, `$!` is that subshell's pid, not
  the program's, so a kill by it leaves the program running (two agents once shared a data directory that way): run
  `cd dir` on its own first, then `(exec cmd) &`, and check `ps -o comm= -p $pid` names the program.
- A router test failed once in a full run, "the router never said it listens on [(34083, ..)]" after "Address already in use":
  it took its port with `bind(0)`, let it go and had the router bind it, and another test's `bind(0)` (which the kernel
  hands odd ports of its ephemeral range) took it between the two and held it. 8 runs of 25 failed beside 10,000
  listeners on kernel-picked ports, each held 10 s; two such ports asked for one after the other could even be the same.
  A test's own listener takes its port from `weft_testkit::free_port` or `free_ports`, below the ephemeral range, as the
  agent picks an app's.
- `keeps_the_port_when_the_router_is_only_not_listening` failed on CI (`assert` on `port {first}` while the error named
  another): under parallel nextest something else bound the caller port between `give` and `calls`, so `calls` gave
  another port as when something takes it. The test retries until the free-port path holds (`caller_ports_tests.rs`).
- A router sent SIGTERM seemed to take 1 to 2 s to go (`while kill -0 $pid`), with or without requests to finish: in
  this cloud sandbox an exited process stays a zombie until it is reaped, and `kill -0` still finds it. Time an exit by
  `/proc/<pid>/stat`'s state reaching `Z` (18 ms for the router).
- The dashboard gate failed with "EADDRINUSE 127.0.0.1:4711": a control plane started by hand held the port its
  Playwright features start their own on (4710 to 4769, twenty for each shard). Start a hand-run control plane on another
  port (4790, say).
- The gates failed with "No space left on device" (Postgres first) while `df` showed room: the session's disk
  allowance was spent, 18 GB of it in `target/debug/build/<crate>/<hash>/`, one folder per build ever made. Free
  it with `find target/debug/build -mindepth 2 -maxdepth 2 -type d -mmin +240 -exec rm -rf {} +` (cargo rebuilds
  any it needs) and `rm -rf target/debug/incremental`, then remove `/tmp/weft-postgres-*` no Postgres runs in.
- A preview's smoke test said "no screenshot: Chrome took longer than 60 s": chromedp's headless shell (158 and 159, in
  runc, in a chroot or straight on the host, whatever flags) never draws in this cloud sandbox; every process just
  waits. The sandbox's Chrome for Testing (`/opt/pw-browsers`) draws in 0.1 s. For a hand run, make a local image from
  it with `tools/e2e/chrome-image.sh` and start the agent with `WEFT_SCREENSHOT_IMAGE=localhost/weft-try-cft:158`.
  Build containers here have no DNS, so an image cannot be made with `RUN apt-get`.
- The features test aborted with "has overflowed its stack" after a change that grew nothing near it: the step that checks
  every operation has a `weft` command built clap's whole command tree (`Cli::command()`, deep in a debug build) on the
  test thread, which also polls every scenario, and it had been a hair under that thread's 2 MiB. A step that builds the
  CLI does it in `spawn_blocking`, as `weft()` does. To find such a step: the run passes with `RUST_MIN_STACK=8388608`
  if it is depth, not recursion; then run each feature alone (`WEFT_FEATURE=<name>.feature`) to find the one that aborts.
  When every feature aborts before its first step ends, it is the scenario's world: cucumber's futures hold `Weft` by
  value, and a debug build copies it dozens of times a frame (at 6 KB it took the whole 2 MiB, 360 KB in one frame). A
  field holding more than a few hundred bytes inline is boxed (`config`, `control_plane`, `mcp`). `gdb -batch -ex run
  -ex bt` on the binary `cargo nextest list -p weft-features --message-format json` names shows the frame.
- An app under gVisor said "cannot create /run/weft/output: Permission denied", and chowning the file first did not
  help: a detached `runsc run` hands the stdio file it is given to root. Under gVisor the app keeps the output runsc
  hands it, with no reopen and no output mount (decision 0107); runc's wrapper still reopens it, for CRIU.
- runsc 20230807's systrap platform never ran a process in this cloud sandbox (a nested VM; 20261207.2's does): every
  container hung silently. The agent tries runsc's default for 5 s and then uses `ptrace` (`crates/adapters/runc/src/check.rs`); name one with
  `WEFT_GVISOR_PLATFORM`. A runsc `delete` without `--force` left such sandboxes running (114 after one test run): runsc
  has `delete --force` and `list --format json` as runc does, so pass them through unchanged. Rootless runsc cannot
  start in a user namespace the config names: under gVisor rootless, the config names none. Find leftover sandboxes
  with `pgrep -a runsc` and kill those whose `--root` folder is gone. 20261207.2's systrap runs here as root but never
  runs a rootless sandbox's app (its output stays empty, its sandbox up): a test of an agent that is not root chooses
  its platform as that agent does, by a check started rootless as `nobody` (`with_runsc::not_root::engine`).
- gVisor's tests passed here and failed now and then on CI, an app's output empty and its sandbox gone: Ubuntu 26.04's
  runsc (20240729) panicked "running on goroutine 824633732608 (task goroutine for kernel.Task ... is 0)" as a shell
  waited for a command it started. It reads goroutine ids at the wrong place in Go's runtime (that "id" is a heap
  address); 20230807, here, does not. The agent's check runs eight child commands before its word and refuses such a
  runsc (decision 0107); CI installs gVisor's own release (20261207.2 passes here), pinned by its sum in `ci.yml`. The tests
  print what runsc said before its first goroutine.
- After the cloud sandbox restarted, `weft-adapter-runc`'s image tests failed with pasta's "Failed to open() /dev/net/tun:
  Permission denied": the restored machine's `/dev/net/tun` is `0600`, where Ubuntu and Debian leave it `0666` for the
  app's user (decision 0077). `chmod 0666 /dev/net/tun` makes it a server's again; `uptime` says whether it restarted.
- In the cloud sandbox, the agent's fetches of Node and package managers (decision 0090) fail TLS verification:
  nodejs.org and registry.npmjs.org come through the sandbox's HTTPS proxy, whose certificate Mozilla's roots do not
  hold. The agent trusts the roots in `SSL_CERT_FILE` in their place when it is set (`/root/.ccr/ca-bundle.crt`
  here, which the session's shell already sets). Never turn verification off or route around the proxy. On 10 December
  2026 every build failed with "could not fetch Node's list of releases: ... invalid peer certificate: UnknownIssuer":
  that bundle had come to hold 33 roots, none of Google's, and the proxy now passed nodejs.org through with its own
  chain (Google Trust Services), while `curl` still fetched it. Start a hand-run stack with a bundle that joins both:
  `cat /usr/share/ca-certificates/mozilla/*.crt /root/.ccr/ca-bundle.crt > /tmp/weft-e2e/roots.pem`, then
  `SSL_CERT_FILE=/tmp/weft-e2e/roots.pem tools/e2e/up.sh`.
- A CI run was cancelled at its ten-minute limit while the dashboard's features ran (`28ddf29`): the push touched
  `Cargo.lock` and one spec, so every gate ran, TLC on all 25 models (135 s) for one new spec. TLC now checks only
  the models a changed spec reaches (`xtask/src/specs.rs`), and every model only when how TLC checks them changes;
  and `tools/check-specs.sh` checks its 94 configurations side by side, one per processor (each is a JVM that mostly
  starts up), each with its own temp folder (TLC copies Naturals.tla there; shared, a run read it half written):
  every model in under a minute where it took 113 s. A full run was 470 to 510 s: a gate that grows a minute meets the limit.
- A run that needed every gate was cancelled at its ten-minute limit again (`5cccea3`, the dashboard's features at 123
  of 152): a full run had grown to about 11 minutes. The features test took 75 s, 63 of them one scenario waiting out
  three 20 s holds: a held claim measured its hold on a timer alone, so a scenario's clock jump woke it to nothing new
  and the server called in only once the hold ran out, and the step that stands in for the autoscaler's timer
  announced nothing where the timer did. A hold now ends on the control plane's clock too, the autoscaler and the moves
  loop announce in what their steps share with their timers, and the features test takes about 22 s. The dashboard's
  control plane builds beside its Node steps. A test that sets the features test's length shows with a
  `before`/`after` hook that prints each scenario's time; more concurrency does not shorten it.
- A full run was cancelled at its limit a third time (`d60c3a6`, 553 s of gates before TLC's 104): TLC beside the
  dashboard's browser features, there to save its time, slowed each scenario from 1.2 s to 2.4 s on GitHub's runner,
  where here, with a whole core per processor, it cost a fifth. TLC runs alone now, on the models a changed spec
  reaches, with one more (`CloudLimit`) when `.github/` or `xtask/` changes and every model only when
  `tools/check-specs.sh` does; the browser features run in two shards side by side (189 s to 110 s here, on the same
  processor time); the dashboard's type checks run beside its build. Time a gate on the runner before putting
  another beside it.
- A run was cancelled at its ten-minute limit a fourth time (`5dccc52`), its gates all green in 548 s and cut in the
  cache step after them: the commit added a crate (`Cargo.lock`), a heavy-suite job (`.github/workflows/heavy.yml`)
  and an xtask command (`fuzz`), and any `.github/` or `xtask/` change ran the marketing site's and the dashboard's
  gates too (310 s). Only `ci.yml` and the xtask files that run the web gates start them now; `heavy.yml` and the
  rest of `.github/` start nothing. A change that adds a crate lands apart from one to how the gates run.
- A run was cancelled at its ten-minute limit a fifth time (`b47a2e4`), 2 s before its last dashboard scenario ended:
  the commit put the web lint (15 s) into `gates.rs`, so every gate ran. Its log (`gh api
  repos/Weftsh/weft/actions/jobs/<id>/logs` has each line's time) showed the dashboard's two shards at 148 s, one of
  them waiting on whole files the other did not have. The web lint now runs beside clippy and the tests, the shards are
  three, split scenario by scenario (116 s to 93 s here, on four processors as the runner has), and Next's own type
  pass is off where the gate's `tsc` checks the same files after the build (8.5 s on the runner). Before adding a gate
  that a full run takes, read the last full run's log for how near its limit it ended.
- A run was cancelled at its ten-minute limit a sixth time (`f1bb24e`), as the dashboard's gate began: one push carried
  a change to the domain, so every crate was checked and built again (clippy 135 s where it takes 28, the tests' build
  150 s), a change to the contract, which starts the dashboard (160 s), and one to `docs/guide.md`, which starts the
  marketing site (82 s): about 13 minutes with coverage. The cache was not at fault (a manifest's change misses
  rust-cache's key, and its fallback restored the same 1 GB). A change to the domain goes to main in a push of its own,
  apart from what starts the web gates (the contract, `web/`, the guides weft.sh renders): when a feature touches both,
  push it a layer at a time, each push green before the next. To confirm a cancelled push's tree, start CI by hand on
  main (`gh api -X POST repos/Weftsh/weft/actions/workflows/ci.yml/dispatches -f ref=main`, 20 minutes, every gate).
- The marketing site's gate failed on CI with /pricing at LCP 1653 ms (753 on its first run, nothing changed): Chrome had
  painted the header before the page's content (a page that arrives in two pieces, as over 4G or to a busy machine's
  parser), and Lighthouse's simulation then counts every request that ended before the largest paint, all four fonts,
  where a page painted whole counts only what blocks rendering. Base.astro holds the first paint for the footer
  (`<link rel="expect" blocking="render">`; Chrome lifts it once the element is inserted, so it names one after the
  content), and the gate's server sends each page in two pieces (`tests/serve.mjs`), so every run tries it. An LCP of
  1500 to 1650 ms where it read about 760 points here: compare the run's observed first and largest paints. Later
  the gate missed on a page nothing had changed (3 of 14 runs at 1653 ms, painted whole at 140 ms in all 14): in
  exactly those 3, Chrome had stamped the largest paint 1 µs after the first, and Lighthouse took it for a later
  paint. The gate judges such a run by its first paint, simulated, and marks its LCP `*` (`tests/lighthouse.mjs`).
- A dashboard scenario read "weft srv_undrained went offline" as the newest change where it had just added a member:
  the scenarios share a team, a server another scenario made calls in once, and a minute later the control plane logs
  it offline. A step that reads the activity log reads the newest change a person made (`by` is not `weft`).
- Two dashboard scenarios failed on CI only, under load: an import timed out at 30 s on a step that checked once
  (`if (await button.isVisible())`) while the form's code was still on its way, and a cloud's "new server" was one its
  autoscaler had added, which it does once the test server has been quiet a minute. A step waits for what it checks
  (`await expect(a.or(b).first()).toBeVisible()` before `isVisible()` or `count()`), and a scenario's cloud account has
  its autoscaler off. To find these here, delay every `_next/static/chunks/` request after the first three by 1.5 s
  with `page.route` in the auto fixture of `tests/steps/fixtures.ts`, and run the whole suite.
- The dashboard's gate failed with "TS6053: File '.../.next/types/cache-life.d.ts' not found" after a run that had
  passed, nothing in the dashboard changed, and five runs by hand never showed it: its `tsc` ran beside `next build`,
  read the file list from the last build's `.next/types` (its tsconfig includes them), and the build removed them
  before `tsc` opened them. The gate checks the dashboard's types once its build has ended (`xtask/src/dashboard.rs`).
  Never run anything that reads `.next` beside `next build`.
- Two checkouts of this repo built into one target folder mixed their crates (2ebeafb's `weft-contracts` failed against
  another commit's `weft-domain`): cargo names a workspace crate's artifacts by its place in the workspace, not by the
  folder, and found the other checkout's sources unchanged. Build them from one folder, refilled with its files dated
  now (`tar -x -m`), as `tools/upgrade-test.sh` does, or give each its own target folder.
- Semgrep read a file `.semgrepignore` leaves out when the file was named on its command line, and `semgrep --test
  .semgrep` found no tests: name a change's files as `--include=/<path>` of a scan of `.` (`xtask/src/semgrep.rs`), and
  test the rules from inside `.semgrep`. A YAML rule's fixture is `<rule>.test.yml`, and `metavariable-regex` is anchored
  at the start: begin a pattern that may match mid-text with `(?s).*`. A `nosemgrep` goes on the line a finding starts on
  or the line before it. Pass `--disable-version-check` to every semgrep command: `semgrep --version` waited 98 s here
  on its check for a newer release.
- ZAP cannot be fetched in the cloud sandbox (the proxy refuses its release from github.com) and there is no docker
  here: try `tools/zap-scan.sh` with `ZAP_COMMAND` naming a stand-in that writes `zap.json` as ZAP's
  `traditional-json` report does, and leave ZAP itself to the heavy suites (`-f suites=zap`). Do not retry the
  download.
- Every fuzz target failed at once on GitHub's runner ("can't find crate for `core`", "sanitizer is incompatible with
  statically linked libc", for `x86_64-unknown-linux-musl`) and passed here: cargo-fuzz builds for the target its own
  program was built for, and the prebuilt one `taiki-e/install-action` gives the runner is a musl build. `cargo xtask
  fuzz` passes the pinned nightly's host (`rustc -vV`) as `--target`, and builds each target before running it, so a
  fuzzer that does not build is never reported as one that found something.
- `pip install --user semgrep` replaced packages the system's Python tools pin (openapi-spec-validator's `jsonschema`),
  which then failed: never install into the system's Python. Semgrep lives in a virtualenv, `~/.cache/weft-semgrep` as
  CI's does.
- Every dashboard scenario failed with "Applying inline style violates the following Content Security Policy directive":
  the UI SDK writes its styles as `<style>` elements unless the page has `<meta property="csp-nonce">`, with which it
  hands them over as constructed style sheets, which a policy allows. The dashboard's layout carries it (decision 0120);
  a library that adds styles or scripts at run time is found with a `securitypolicyviolation` listener that logs each
  event's `sourceFile`, `lineNumber` and `columnNumber`.
- Every button in the dashboard was plain 16 px text and no checkbox could be seen, and nothing failed: a
  `button { background: transparent; border: none; font: inherit }` in `globals.css` stood in no cascade layer, and what is
  in none beats every Tailwind utility, which are in one. An element's rule goes in `@layer base` (preflight has already
  reset the browser's button). `cargo xtask check` refuses one outside a layer (`xtask/src/css_layers.rs`), and the
  dashboard's guardrails fail on a control whose classes give it a background it does not have.
- Every confirm dialog in the dashboard opened at the window's top left, its title above it, and nothing failed: the UI
  SDK resets a popover dialog's place in `@layer ui-sdk`, and under the page's CSP its styles are adopted sheets, which
  come after the page's, so that layer was declared after Tailwind's and beat `left-1/2`. `globals.css` declares `@layer
  ui-sdk;` before Tailwind, as the SDK's `writeStyle` says to; `startConfirming` holds each dialog wholly on screen. A
  utility that does nothing: list the rules that match the element, sheet by sheet with their layers, adopted ones too.
- CI's coverage gate read `weft-adapter-runc` at 0.00% while all 96 of its tests passed: GitHub's runners are Ubuntu
  26.04, whose `sudo` is sudo-rs, which ignores `-E` from 0.2.8 (it prints a warning, which nextest hides) and runs
  the command with a reset environment, so the tests run as root never saw `LLVM_PROFILE_FILE` and wrote their counts
  where the report never reads. A variable anything run under sudo needs is named (`--preserve-env=NAME`, which both
  sudos honour): see `SUDO` in `xtask/src/containers.rs`.
- A full features run failed once with "Nothing counted for shop in the last 7 days on its servers (1 server read)",
  and passed five times alone: the router marked a minute kept, out of memory's unkept ones, before its line reached its
  day file, and a full-metrics read between the two found it in neither place. `Meter` holds one lock from the hand-over
  to the write and across a read of memory and files (`keep_ended`, `keep_all`, `read_kept`); its test reads in a loop
  beside a keeper and fails without the lock. A count that is right alone and zero under load points at two halves of
  one move read apart.
- On Debian 13 the VM test's agent ran apps and builds as plain processes: "runc cannot make a container here ... error
  mounting "/etc/resolv.conf" ... flags: 0x5027: operation not permitted". In a user namespace the kernel refuses a
  remount that would drop a flag the source's own mount has; Debian 13's `resolv.conf` is on `/run`, mounted `noexec`; and
  runc before 1.2 remounts a read-only bind with only the flags it is given (1.2 and later add the rest, so Ubuntu never
  showed it). What a container only reads is mounted `noexec` (`config::read_only` in the runc adapter). To try an old
  runc here, unpack Ubuntu's (`apt-get download runc=1.1.12-0ubuntu3`, then `dpkg-deb -x`) and never install it.
- The load suite's wake storm took 7.9 s at the 95th percentile once apps had networks of their own, its late answers
  about 1, 3 and 7 s behind the rest: pasta takes every connection the router opens at once, and its own connections
  then overflowed the app's queue of connections not yet taken (five, for Python's `http.server`), so the kernel tried
  each dropped one again on its retry timer. The router opens at most four new connections to an app at once
  (`bins/router/src/opening.rs`). Answers late by those whole steps point at a full accept queue; `weft-load storm`
  straight at the app shows whether the app alone overflows.
- A frozen app on an arm64 Ubuntu 26.04 VM started afresh where it should have woken, now and then: CRIU said "BUG at
  criu/pagemap-cache.c:143". 26.04's glibc marks thread stacks' guard pages with `MADV_GUARD_INSTALL`, CRIU 4.2 lists those
  regions out of address order, and its pagemap cache asserts on them, on arm64 only (x86-64's `[vsyscall]` stops the walk
  first). runc checkpoints with `CRIU_PMC_OFF=1`: see [`docs/solutions/criu-and-runc.md`](docs/solutions/criu-and-runc.md),
  9. A CRIU assertion that only some runs hit points at an app's memory layout: read CRIU's source at the line it names
  (Ubuntu's `.orig.tar.xz`, unpacked and read, never built).
- A server read offline for good while its agent ran: the session's disk had filled, `eprintln!` panicked in the agent's
  loops that print (jobs, crons, house-keeping) and each ended alone, while two that print nothing while idle kept the
  process up, so systemd (`Restart=always`) never started it again. A loop meant to last as long as its process ends the
  process when it ends (`together` in `bins/agent/src/held.rs`; the control plane's tasks, `Loops` in
  `bins/control-plane/src/loops.rs`; the router's, `Duties` in `bins/router/src/duties.rs`, which says why it stops
  without `eprintln!`, as that would panic again). `gdb -batch -p <pid> -ex 'thread apply all bt 3'` shows which loops a process has
  left; to try a full disk, give a program its output on a 64 KB tmpfs (`mount -t tmpfs -o size=64k`), padded to a whole
  page (tmpfs fills a page it has already handed out, and pads the log again once start-up has written to it), then fill
  the rest.
- The Release rehearsal's dashboard job failed at once with `ERR_PNPM_BAD_PM_VERSION` ("configured to use 10.28.0 of pnpm.
  Your current pnpm is v12.28.0"): corepack takes the pnpm the nearest `package.json` with a `packageManager` names, and
  `pnpm --dir web ...` run from the repo's root, which has no `package.json`, got corepack's own default. Run pnpm from
  `web/` or below (`working-directory: web`), as CI and `heavy.yml` do. `corepack pnpm --version` from each folder shows it.
- A dashboard scenario failed once with "Deploy a branch" still `aria-expanded="false"` 5 s after `reveal` clicked it: the
  form opens by itself once its list loads empty (`openAtFirst`), and the list landed between the step reading the button
  and clicking it, so the click closed it. `reveal` clicks again until the form stays open. Found by holding the list's
  answer a second (`page.route`) with 1.5 s between the read and the click: it failed every time, and passes with the fix.
- A features step that sends 20 requests at once to an app just deployed waited 10 s now and then (1 run in 8) and saw
  fewer than 20 in flight: 1 or 2 of them were answered "No app is deployed at shop.weft.test." while the rest reached
  the app. The router reads a changed routes.json in one request at a time, and the others meanwhile use the table
  before the change (`Watched::current`), which lacks a name the change adds. A name the table lacks is looked for again
  in the change, waited for (`match_route`, `bins/router/src/matching.rs`). A step that times out on a count: print what
  each early-finished request was answered before suspecting the count. The same table turned away, over the channel
  between routers, a peer the change adds: a spread answered 503, its router logging "tls handshake eof". A router reads
  its peers from the newest table (`State::fresh_table`). And a router whose previews wildcard was refused asked for no
  certificate at all (wildcard-previews.feature, on CI): its certificate pass read the table before the change, which
  lacked the preview's host, which waited for the next pass, 10 s later. It reads the newest table too (`issuing.rs`).
- A features scenario that judges latency (replicas.feature, decision 0170) passed alone, and beside six CPU burners,
  and failed every full run: a full run adds a quarter to half a second to every answer on the router's side (its
  scenarios share one runtime), which does not grow with an app's queue, so four waiting on a 0.1 s app never read as
  twice its calm speed. Hold such a scenario to a queue that outweighs it; the step that counts an app's processes says
  what the agent remembered and the router reported when it fails, which found it. A full gates run then learnt a calm
  of 0.8 s while busy and saw six waiting at 1.47 s once idle: load moves between the two. The queue outweighs the calm:
  0.3 s an answer, seven waiting, and enough requests that the calm answers have left the router's window before the
  agent looks. Ten answers in ten seconds do not bound their middle one: a full gates run learnt 1.15 s from a fresh
  app's first answers (0.9 to 1.9 s, then 0.3 s once it settled), counted the moment there were ten. The calm step
  sends on until the router counts three more than the agent needs, the middle one under 0.8 s (`CALM_UNDER`). That
  scenario's failure message reads the router ten seconds after the agent's turn, so it says nothing of what the turn
  read: print apps.json and load.json right after `the server takes its next turn` to see that.
- A gVisor test failed with "chown: changing ownership of '/tmp/weft-gvisor-runtime-28894-0/run/state/null-netns': Operation
  not permitted" in a folder made at 06:19, hours before the run: runsc 20261207.2 mounts a network namespace at `null-netns`
  in its state folder, which nothing took down, so every test's folder stayed (1,016 in a day), and a test whose process id
  came round again was handed that folder, mount and all, as `TempDir` ignored a removal that failed. `TempDir` now takes
  down what is mounted inside it, lazily, before removing it, and passes over a name it cannot clear
  (`crates/testkit/src/temp_dir.rs`). `grep -c null-netns /proc/self/mountinfo` after a run should not grow.
- A features scenario that stops the control plane failed once with "something still answers at 127.0.0.1:<port>": the
  socket holding its port while down set `SO_REUSEADDR`, and Linux lets two sockets that set it share a port while
  neither listens, so any listener bound to that port by number (Rust's std sets it on every one) took it. A socket
  that holds a port sets `SO_REUSEPORT` alone (`hold` in `crates/features/src/steps/down.rs`).
- That step failed again, "something still answers at 127.0.0.1:38701", with nothing else on the port: a child process
  forked anywhere in the test process holds a copy of every descriptor until it runs its program (only then does
  `CLOEXEC` close them), so a listener dropped meanwhile listened on. In a 1 GB process with four threads starting
  children, 876 of 1,000 listeners just dropped still answered a connect. `stopped` there shuts the listening socket
  (`shutdown` acts on the socket, not one descriptor) as well as dropping it; a step that can wait polls until refused.
- A failover scenario passed alone and failed on CI (`failover.feature:78`, the app never started again on the server
  the autoscaler made): the pool's routers share a port the kernel picked, and once a failed server's router let go of
  it, another scenario's listener on `127.0.0.1:0` was given it and answered the control plane's look in its place. The
  step that fails a server holds its router's port before the router stops (`fails` in `steps/failover.rs`, each router
  a `shared_listener`). Found by running the feature beside a script holding 13,900 listeners on `127.0.0.1:0` that
  answer 404, nearly every odd ephemeral port (port 0 hands out odd ones): it failed every run, and passes with the hold.
- A features scenario failed once on CI, "srv_2's router cannot listen at 127.0.0.2: Address already in use": a pool's
  routers share one port, each at an address of its own, and the kernel had picked it as free at srv_1's, 127.0.0.1. The
  router's own tests, run beside it, bind their visitors to 127.0.0.2 on port 0, and such a port stays taken at that address
  alone, for a minute after the visitor left too. The pool's port comes from `weft_testkit::free_port`, below that range.
- A features scenario under load had a function answer 502 "This app is not answering" between two answered requests,
  the router logging "connection closed before message completed": its pool handed the request a connection the app
  (Node, which closes one idle five seconds) closed as it arrived. A bodyless request whose method may be repeated is
  sent again on a new connection when one opened before it closes under it (`bins/router/src/again.rs`); to see such a
  close, an app that answers each connection once and closes it as the next request arrives (`again_tests.rs`).
  A job's delivery, a POST, met the same close under load (jobs.feature, "sent 1 at /api/fail, not 2": its first
  attempt spent): this server's own delivery is sent again with its payload, a visitor's POST never.
- A gates run's features test took 290 s where it takes 25, two agents failing "cannot reach the control plane ...
  timeout: global" (their 50 s limit), while a grep of mine kept the disk busy: the harness's stand-in for the router's
  load report wrote `load.json` on the runtime's four worker threads, which every scenario and control plane share, ten
  times a second per server, and gdb caught the workers in `std::fs::rename` under `report_load`. It writes in
  `spawn_blocking` now, as the router does (`crates/features/src/steps/builds.rs`); beside a grep of the scratchpad and a
  writer syncing each 4 KB block, a run took 356 s before and 93 s after. To find what holds a runtime's workers: `gdb
  -batch -p <pid> -ex 'thread apply all bt 15'` every few seconds, read for the workers: the four LWPs right after the
  test's own thread, the test's pid plus 2 to 5, all named `tokio-rt-worker` (threads they start take the name too, and
  LWP numbers wrap round in a long run, so the lowest are not the first). Run nothing disk-heavy beside the gates.
- A full features run beside another (load 67) failed failover.feature's "keeps its apps" with "its router was not
  reached: no answer within 5 seconds": the steps asked a scenario's router with 5 s where the control plane waits
  `CHECK_TIMEOUT` (10 s), and every scenario's router shares one runtime, whose workers gdb found busy and waiting on
  malloc's lock, not held by the harness. The steps wait `CHECK_TIMEOUT` (`steps/failover.rs`) and print looks over 2 s.
- Runs that changed the control plane took 9 to 9¾ of their ten minutes, 90 to 108 s of it the dashboard gate's `cargo build
  -p weft-control-plane` after the tests had just built it: cargo unifies features across the packages one command names,
  so the tests' build (the control plane beside the agent, the CLI, the features and fuzz crates) turned on more of tokio's
  and hyper's features than the control plane alone, every Weft crate above them hashed differently, and CI caches no
  Weft crate. The dashboard takes the program the tests' build writes for the control plane's own tests when it was
  written since they started (`xtask/src/dashboard.rs`). To see why two builds share nothing, compare `cargo tree -p A -p
  B -e normal,build,dev --format '{p} [{f}]' --prefix none` with the same for one package.
- A run was cancelled at its ten-minute limit a seventh time (`8e92b16`), every gate green, 2 s after the dashboard's
  last scenario: a push that adds an operation changes the contract (every Rust test, 220 s on the runner),
  `skills/weft/reference.md` and `docs/guide.md` (the marketing site, 86 s, 62 of them Lighthouse on six pages) and
  `web/sdk/src/operations.ts` (the dashboard, 198 s). Lighthouse now judges only the pages a change can move
  (`xtask/src/site.rs`): a guide alone moves the page it renders at, the agent skill, served as text, none. The run
  started by hand on that commit passed in 14 minutes. A push that adds an operation leaves its guide's words to a push
  of its own when it can.
- A run was cancelled at its ten-minute limit an eighth time (`827227b`), in the dashboard's gate: the commit changed
 `xtask/src/site.rs`, so every crate's tests ran (327 s) and every web gate after them. A full run had taken 535 to
 563 s in the week before, and this runner was a quarter slower throughout (clippy 51 s where it took 34, the site 84
 where it took 71), so a run with every gate no longer fits ten minutes with any margin. A run with both Rust tests
 and a browser gate now has nineteen minutes for its gates, as one started by hand has (`Plan::gate_minutes` in
 `xtask/src/affected.rs`, read by `ci.yml`), and xtask's files that run only web gates are no longer a global input.
 Compare a slow run with the last that passed step by step (`gh api repos/Weftsh/weft/actions/jobs/<id>/logs`) before
 calling a change slow.
- After CI split into legs (decision 0208), the first `main` push (`326d1e5`, run 50892613474) finished every rust
 gate in 716.1 s (11 m 56.1 s) on `ubuntu-latest` and GitHub killed the gates step at the twelve-minute
 `rust_minutes` cap. Raise the step budget with real headroom (eighteen minutes with crate tests, fourteen without),
 keep the `rust` job at least five minutes above that step (twenty-five), and hold both floors in
 `xtask/src/workflows.rs` / `cargo xtask check`. A green "all gates" line followed by a step timeout points here.
- The control plane's feedback tests failed under load (`left: 429, right: 204`): `FEEDBACK_SEEN` is one process-wide
  minute counter, and the case that spends the quota raced the case that posts once. The feedback HTTP tests take turns
  on a mutex and clear the quota first (`clear_feedback_quota` in `feedback.rs`).
- `install_router` tests failed with `Text file busy` (ETXTBSY) under a full `cargo test --workspace`:
  `reinstall_over("0.2.0")` builds two `Router`s on the same `weft-router` path, and `std::fs::copy` onto a
  still-running program fails; and under parallel load this filesystem sometimes returns ETXTBSY on the first
  exec of a freshly written program even on a new path. Stage beside it, `rename` after unlink, and retry
  spawn on `ExecutableFileBusy` (`install_router_tests.rs`).
- `weft-features` failed with "the agents of these servers had not stopped 120 s" naming a
  `weft-features-late-*` folder: `an_agent_that_never_stops_is_named` left its reaper in the process-wide
  `LATE` list, and without nextest every lib test shares one process. Stop the agent and drain `LATE` at
  the end of that test (`late_tests.rs`).
- `install::apt_tests` failed with "pasta … does not acknowledge TCP keep-alives" or `dpkg` needing root:
  the step those tests extract once ended at `tmp="$(mktemp -d)"`, and decision 0202 put `pasta_keeps_tcp_alive`
  (and pasta's AppArmor) in that range, so the apt mock hit the real host. Cut the step at `pasta_keeps_tcp_alive`;
  keepalive and AppArmor have their own tests.
- A dashboard scenario failed on every branch from 00:00 to 00:07 UTC ("Expected substring: since 23:59 UTC", "Received
  string: ... since 21 Dec, 23:59 UTC"): it said production went down seven minutes ago, which was the day before, and the
  dashboard rightly gives the date then. A step that puts a time some minutes back allows for the date, or fixes the clock,
  and the words' own unit test says which is shown. When a test fails on branches with nothing in common, look at the hour.
- `https.feature`'s "answers over HTTPS" panicked `UnexpectedEof` / missing TLS close_notify under load (run
  50895617272): the step asks `Connection: close`, and rustls treats a FIN without close_notify as an error once
  the HTTP body is already read. `https_get` treats that UnexpectedEof as end-of-stream when bytes have arrived.
- The marketing site's gate failed on unrelated pushes, "Axe finds nothing wrong" cut at 30 s: it read 16 pages at two
  widths one after another, 18 to 30 s on the runner, so each new page brought it nearer Playwright's fixed limit. It
  reads them in three tabs, and a scenario's limit grows with the pages (`web/site/playwright.config.ts`).
- `main` went red on a merge of two pull requests that were both green and conflicted in no line (#105 on top of #115, 22
  December 2026): #105 brought the check that lists what reads a request's body, and #115 had raised four such limits
  since #105's CI ran. Seconds of `cargo xtask check` on the two together find it: see "From a feature to main", step 10.

## Map

<!-- weft:crates:start -->
| Crate | Layer | What it is | Depends on |
| --- | --- | --- | --- |
| `bins/agent` (`weft-agent`) | bin | The agent on each customer server: dials out to the control plane, claims build jobs under leases and runs them (from a clone, or from a folder someone uploaded to deploy, fetched from the team's bucket or the control plane, checked against what was packed and unpacked within limits), each command in a container of its own where apps run in one (runc's, or gVisor's where the server asks) (with a host for a build output's Node functions and those in `api/`), on the Node and package manager the repository asks for, fetched from nodejs.org and the npm registry, and the Hugo or Zola a site asks for, from their GitHub releases, each checked and kept on the server, and a Jekyll or Middleman site on Ruby's system, a read-only root built once from Ruby's pinned image with buildah, and a person's one-off command once, the same way, in a throwaway copy of a deployment's build with the app's variables, and each cron's command of the productions on it at its time, the same way; builds an app from its Dockerfile with buildah where it has one, each project's builds starting from what its last build kept (its package managers' downloads and its framework's cache, production's and previews' apart, in the team's bucket too), keeps the routed apps' processes running, each given the server's public identity key, with as many replicas of each web process as the router's load report wants, replaced without dropping a request; keeps every build it makes in the team's own bucket when it has one (on one of the team's build servers, a deploy built ahead for the server its app runs on, kept there before it is reported, and nothing of it run), and takes any routed revision it has no build for from there, with its apps' image and page caches, which it sends there once a minute, or builds it again from the same commit; delivers the background jobs of the productions placed on it, each POSTed through the router with the app's own key and reported; sends the router's access log with the apps' own; keeps every line the control plane took from here in each project's whole log on the server, 14 days and 256 MB of it, for the router to answer; freezes and wakes them as the router asks, and has the control plane publish the DNS-01 values the router proves the previews wildcard with; takes its part in moving an app between servers (built here but not run until it arrives, or stopped once the router lets go of it as it leaves, each step reported); measures what each routed app wrote to its own folder on the server's disk, once a minute, and sends what changed; and moves itself to the release the control plane names, once Weft's signature on it checks out, keeping the one before to go back to; and keeps a floor of its server's disk free, removing the builds no table routes and then stopping the app that fills it, starting nothing new until there is room | `weft-adapter-buildah`, `weft-adapter-config-dockerfile`, `weft-adapter-config-procfile`, `weft-adapter-config-vercel`, `weft-adapter-crypto`, `weft-adapter-frameworks`, `weft-adapter-fs`, `weft-adapter-git`, `weft-adapter-process`, `weft-adapter-runc`, `weft-adapter-s3`, `weft-adapter-system`, `weft-adapter-toolchains`, `weft-application`, `weft-contracts`, `weft-domain`, `weft-folders`, `weft-ports` |
| `bins/agent` (`weft-agent`) | bin | The agent on each customer server: dials out to the control plane, claims build jobs under leases and runs them (from a clone, or from a folder someone uploaded to deploy, fetched from the team's bucket or the control plane, checked against what was packed and unpacked within limits), each command in a container of its own where apps run in one (runc's, or gVisor's where the server asks) (with a host for a build output's Node functions and those in `api/`), on the Node and package manager the repository asks for, fetched from nodejs.org and the npm registry, and the Hugo or Zola a site asks for, from their GitHub releases, each checked and kept on the server, and a Jekyll or Middleman site on Ruby's system, a read-only root built once from Ruby's pinned image with buildah, and a person's one-off command once, the same way, in a throwaway copy of a deployment's build with the app's variables, and each cron's command of the productions on it at its time, the same way; builds an app from its Dockerfile with buildah where it has one, each project's builds starting from what its last build kept (its package managers' downloads and its framework's cache, production's and previews' apart, in the team's bucket too), keeps the routed apps' processes running, each given the server's public identity key, with as many replicas of each web process as the router's load report wants, replaced without dropping a request; keeps every build it makes in the team's own bucket when it has one (on one of the team's build servers, a deploy built ahead for the server its app runs on, kept there before it is reported, and nothing of it run), and takes any routed revision it has no build for from there, with its apps' image and page caches, which it sends there once a minute, or builds it again from the same commit; delivers the background jobs of the productions placed on it, each POSTed through the router with the app's own key and reported; sends the router's access log with the apps' own; keeps every line the control plane took from here in each project's whole log on the server, 14 days and 256 MB of it, for the router to answer; freezes and wakes them as the router asks, and has the control plane publish the DNS-01 values the router proves the previews wildcard with; takes its part in moving an app between servers (built here but not run until it arrives, or stopped once the router lets go of it as it leaves, each step reported); measures what each routed app wrote to its own folder on the server's disk, once a minute, and sends what changed; and moves itself to the release the control plane names, once Weft's signature on it checks out, keeping the one before to go back to; and keeps a floor of its server's disk free, removing the builds no table routes and then stopping the app that fills it, starting nothing new until there is room | `weft-adapter-buildah`, `weft-adapter-config-dockerfile`, `weft-adapter-config-procfile`, `weft-adapter-config-vercel`, `weft-adapter-crypto`, `weft-adapter-frameworks`, `weft-adapter-fs`, `weft-adapter-git`, `weft-adapter-process`, `weft-adapter-runc`, `weft-adapter-s3`, `weft-adapter-system`, `weft-adapter-toolchains`, `weft-application`, `weft-contracts`, `weft-domain`, `weft-os`, `weft-ports` |
| `bins/cli` (`weft-cli`) | bin | The `weft` command: every API operation as a command, `--json` on all of them, exit codes a script can branch on, `weft blobs` moving a file straight to or from the team's bucket, `weft deploy --folder`, a folder on this machine packed as `git add -A` would commit it and sent to the team's bucket or else the control plane, and `weft dev`, the app on a developer's machine with its preview variables | `weft-adapter-config-procfile`, `weft-adapter-config-vercel`, `weft-adapter-crypto`, `weft-adapter-frameworks`, `weft-adapter-fs`, `weft-application`, `weft-contracts`, `weft-domain`, `weft-ports` |
| `bins/control-plane` (`weft-control-plane`) | bin | The control plane: the HTTP API every client uses (dashboard, CLI, MCP, agents), taking a token or a browser's sign-in session, and the dashboard's files; every operation as an MCP tool at /v1/mcp, for a bearer token alone, which an MCP client gets by OAuth, a person allowing it on a page of the control plane's own and its code going back only to the person's own machine; the autoscaler looking at the pool every half minute, every server looked at as often (its team told once when it goes offline and once when it is back), each team's alerts mailed to the addresses it confirmed, through the operator's SMTP relay, every half minute, apps moving between a team's servers taken a step on every half minute (each server told its part in the routing table, each agent's report taken once), each production checked from outside once a minute, product analytics when given a PostHog key, a comment with its preview's link on each pull request, written by the team's installation of Weft's GitHub App or else with a GitHub token when given one, private repositories read through Weft's GitHub App when given one, each team's own bucket, checked before it is kept and handed to the team's servers, and a project's files and the folders uploaded to deploy it in it, moved by URLs it signs and never through it (a folder held here only for a team with no bucket, until its build has ended), and Weft's names in DNS, kept to where apps run: answered by a name server of its own when given an address to listen on, or published in the operator's Cloudflare, Route 53 or DigitalOcean Domains zones when given a token or a key, with the values of DNS-01 challenges its own servers hand over to prove the previews wildcard; and each server's agent moved to the release it names in stages, answered beside each claim, with a kill switch for its operator alone; and the hosted plan when given Stripe's keys: a link per team to pay at and one to Stripe's portal, Stripe's signed webhook read as a prompt, and each plan's quantity kept to the team's servers every half minute; and, when its operator sets them, a team of one's own only for a GitHub account old enough and each team's projects and servers held to a daily allowance; and keyless weft.sh marketing tools at /api/tools/* (vercel.json compatibility via the real vercel.json parser, Vercel→Weft savings, VPS sizing, domain/CAA advice, Next.js Dockerfile generator), CORS open and IP rate-limited, which Caddy on the marketing host proxies; and each team's outbound Standard Webhooks at /v1/hooks (subscriptions, sealed secrets, delivery loop, decision 0209). Never runs customer code | `weft-adapter-cloud`, `weft-adapter-cloudflare`, `weft-adapter-config-vercel`, `weft-adapter-crypto`, `weft-adapter-digitalocean-dns`, `weft-adapter-fakes`, `weft-adapter-fetch`, `weft-adapter-github`, `weft-adapter-nameserver`, `weft-adapter-postgres`, `weft-adapter-posthog`, `weft-adapter-route53`, `weft-adapter-s3`, `weft-adapter-smtp`, `weft-adapter-ssh`, `weft-adapter-stripe`, `weft-adapter-system`, `weft-adapter-vercel`, `weft-adapter-webrisk`, `weft-application`, `weft-contracts`, `weft-domain`, `weft-ports` |
| `bins/router` (`weft-router`) | bin | The edge on each customer server: maps hostnames to builds and serves their files (gzipped once for browsers that take it, answered 304 when unchanged), or passes requests to the app (to the replica with the fewest in flight, reporting each app's load to the agent; a WebSocket stays joined to its replica until it closes), with the deploy's own redirects, rewrites and headers, or a build output's own routes to its files and functions, or a project's functions in `api/`, never serving their source; refuses the addresses each project's firewall names and holds each address to its rate limit, by the connection's address or a trusted proxy's word, before anything else; tells the app who signed in, in a header it signs with the server's own key, and drops any such header a visitor sends; counts who it let in and who it did not, by the minute, for the agent to send as the project's access log; keeps two weeks of each project's minutes on the server, with their busiest routes and slowest requests; answers a project's whole log, as its agent keeps it, and those minutes, each to a grant of its own the control plane signed for that host, good for five minutes; optimises images, its own and those its remote patterns allow; serves HTTPS with certificates it gets over ACME (on the operator's own servers, one wildcard for every preview, its DNS-01 value published through its agent), and freezes idle apps and holds requests while they wake; and, for an app moving between the team's servers, holds its requests as it leaves, then sends them, and the authority's challenges for its names, on to the router it moved to, over the channel between routers each proven by its own key (else HTTPS with the certificate checked), and believes who asked only from a server forwarding to it, by its key where it has one; and, on one of its team's edge servers, passes each connection for an app on another of them on whole, its TLS untouched, after a PROXY header naming the visitor, signed with its own key, which a router believes only from the team's edge servers and, where it knows the sender's key, only so signed, and each plain request on over that channel with who sent it; and moves itself to each release its agent takes, handing its listening sockets to the new release's router, which serves before it stops, so no visitor is refused | `weft-adapter-acme`, `weft-adapter-crypto`, `weft-adapter-fetch`, `weft-adapter-images`, `weft-contracts`, `weft-domain`, `weft-ports` |
| `crates/adapters/acme` (`weft-adapter-acme`) | adapter | CertificateAuthority over ACME (instant-acme): certificates from Let's Encrypt, or any ACME authority, by HTTP-01 challenges the router answers, or for the previews wildcard by DNS-01 values the control plane publishes, with the account kept on the server | `weft-domain`, `weft-ports` |
| `crates/adapters/buildah` (`weft-adapter-buildah`) | adapter | ImageBuilder over buildah: an image built from a Dockerfile on the server with no daemon, its build arguments handed over in a file of their own, its filesystem exported for runc and how it runs read from the image; each build, buildah with it, behind a wall of its own (a network pasta joins to the server's, refused the server's loopback and every cloud's metadata service, and mounts that hide the agent's data folder), each project's production and its previews starting from what their own builds kept (layers and cache mounts, in a store each, base images shared), and each build in a low-priority, CPU-, memory- and process-capped place (the agent's delegated cgroup first) so it cannot starve the agent's heartbeats, all of it stopped at its time limit, and with a raised nofile ulimit so a real npm install does not hit EMFILE | `weft-domain`, `weft-folders`, `weft-os`, `weft-ports` |
| `crates/adapters/cloud` (`weft-adapter-cloud`) | adapter | ComputeProvider over DigitalOcean's, Hetzner's and Vultr's REST APIs: servers made and removed in a customer's own account, with the token they gave, what one costs a month there, and the addresses each provider moves between them (Floating and Reserved IPs) | `weft-domain`, `weft-ports` |
| `crates/adapters/cloudflare` (`weft-adapter-cloudflare`) | adapter | Dns over Cloudflare's API: Weft's names published in the operator's own Cloudflare zones, as DNS-only records marked as Weft's, and the values of ACME's DNS-01 challenges as marked TXT records, one per value, every other record in the zone left as it is | `weft-domain`, `weft-ports` |
| `crates/adapters/config-dockerfile` (`weft-adapter-config-dockerfile`) | adapter | ConfigSource for a Dockerfile: the app is the image it builds, checked line by line for instructions Docker knows, with a warning for those Weft does not apply | `weft-domain`, `weft-ports` |
| `crates/adapters/config-procfile` (`weft-adapter-config-procfile`) | adapter | ConfigSource for a Procfile: web and worker processes, the release phase, and cron jobs, a `cron` process whose command starts with its schedule | `weft-domain`, `weft-ports` |
| `crates/adapters/config-vercel` (`weft-adapter-config-vercel`) | adapter | ConfigSource for vercel.json, honoured key by key (every key not applied listed as a warning); for platform.json, Weft's own file (vercel.json's keys that Weft applies, said the same way, crons that run a command, and a Procfile's processes), every key checked against its published schema; for the Build Output API v3 a build leaves in .vercel/output (routes, static files, Node functions); and CompatibilityReport via analyze(), the same key map as a deploy, for the weft.sh vercel.json checker | `weft-domain`, `weft-ports` |
| `crates/adapters/crypto` (`weft-adapter-crypto`) | adapter | Sealer over XChaCha20-Poly1305, MessageAuth over HMAC-SHA256 and Signer over Ed25519 (RustCrypto): secrets encrypted and bound to what they belong to, inbound webhook signatures checked in constant time, outbound Standard Webhooks signing (`whsec_` secrets and `v1,` HMAC-SHA256, decision 0209), preview grants signed, and each server's own identity key, made once in its data directory, signing who opened an app, and its router's key, made beside it, which proves it to the team's other routers in a certificate of its own; SHA-256 for release sums and PKCE; and OpenSSL Salted__ AES-256-CBC with PBKDF2 for split-channel env export (decision 0200) | `weft-domain`, `weft-ports` |
| `crates/adapters/digitalocean-dns` (`weft-adapter-digitalocean-dns`) | adapter | Dns over DigitalOcean's Domains API: Weft's names published in the operator's own DigitalOcean domains, as A and AAAA records marked by a sibling TXT record as Weft's, and the values of ACME's DNS-01 challenges as TXT records beside a challenge mark, every other record in the domain left as it is | `weft-domain`, `weft-ports` |
| `crates/adapters/fakes` (`weft-adapter-fakes`) | fake | In-memory fakes for every port: what tests and local runs use in place of the outside world | `weft-domain`, `weft-ports` |
| `crates/adapters/fetch` (`weft-adapter-fetch`) | adapter | ImageFetcher over hyper and rustls: remote images from the hosts a deployment allows, each name resolved once and fetched only from public addresses, within a size and a time limit, following no redirects; and UptimeProbe: production checked from outside once a minute the same way, by its head alone, within ten seconds; and CertificateProbe: a custom domain's certificate checked by a TLS handshake with production's own address, as a browser checks it | `weft-domain`, `weft-ports` |
| `crates/adapters/frameworks` (`weft-adapter-frameworks`) | adapter | FrameworkDetector over package.json and the lockfile: the package manager, and Vercel's presets for Next.js, Astro, SvelteKit, React Router, Nuxt, Remix (with a Hydrogen storefront's Oxygen worker), Vite and Node servers, for Hugo and Zola sites, found by their config with or without a package.json, their program asked of the server, for Jekyll and Middleman sites the same way, built on Ruby's system with their gems installed by Bundler, and for the servers Vercel runs from the file that imports their framework (Express, Hono, Fastify, Koa, H3, Elysia, NestJS), run through a host of Weft's that serves whatever that file exports, with the project's functions in `api/` beside it in the same process, and what loads those functions into the Node server of Next.js, Nuxt, Nitro, SvelteKit or Astro before it starts; and a Gatsby site's build hooked as Vercel's builder plugin hooks it, its pages rendered on request and its Gatsby Functions written as a build output, and its redirects read back as routes | `weft-domain`, `weft-ports` |
| `crates/adapters/fs` (`weft-adapter-fs`) | adapter | Local disk: RepoFiles over a checkout, reading nothing a link leads to outside it, and BuildCache, what a project's builds keep for the next one, following no link | `weft-folders`, `weft-ports` |
| `crates/adapters/git` (`weft-adapter-git`) | adapter | Source over the git command line: a shallow clone of a branch, or exactly one commit, a private repository read with a token handed to git in its environment, and what the commit says and who wrote it, as its author wrote them | `weft-domain`, `weft-ports` |
| `crates/adapters/fs` (`weft-adapter-fs`) | adapter | Local disk: RepoFiles over a checkout, reading nothing a link leads to outside it, and BuildCache, what a project's builds keep for the next one, following no link | `weft-ports` |
| `crates/adapters/git` (`weft-adapter-git`) | adapter | Source over the git command line: a shallow clone of a branch, or exactly one commit, a private repository read with a token handed to git in its environment, and what the commit says and who wrote it, as its author wrote them | `weft-domain`, `weft-os`, `weft-ports` |
| `crates/adapters/github` (`weft-adapter-github`) | adapter | GitHubSignIn, GitHubApp and PullRequests over GitHub's OAuth web flow and REST API: who signed in, with their organisations, teams and admin roles; Weft's GitHub App, signing its own JWTs (ring), for which account an installation is on, what it covers, a token that reads one repository and one that writes its pull requests; and the comment on each pull request that says where its preview is, with the operator's token or one of those | `weft-domain`, `weft-ports` |
| `crates/adapters/images` (`weft-adapter-images`) | adapter | ImageOptimizer over the image crate: PNG, JPEG and WebP resized to a width and re-encoded, for /_vercel/image | `weft-domain`, `weft-ports` |
| `crates/adapters/nameserver` (`weft-adapter-nameserver`) | adapter | Dns as Weft's own name server (hickory-proto): the zone, and the values of ACME's DNS-01 challenges as TXT records, held in memory and answered over UDP and TCP, authoritative for Weft's domains alone, refusing everything else and never recursing; and DomainResolver, a custom domain asked of a recursive resolver as a visitor's machine asks it, its CNAMEs kept | `weft-domain`, `weft-ports` |
| `crates/adapters/postgres` (`weft-adapter-postgres`) | adapter | The control plane's stores on Postgres: projects (each firewall changed under the project's row lock, and whether it is private), deployments and aliases (compare-and-set), with the secret key each revision's app was given, the job queue (row locks), background jobs (each delivery claimed with a skipped row lock, a project's waiting held to its most under an advisory lock), servers, where each stands and what its team was last told of it (compare-and-sets judged against its agent's last call) and the secret key each last called in with, the apps placed on them, the moves between them and productions' spreads across them (compare-and-sets under one advisory lock, a switch moving the placement in the same transaction, a drain ending a server's spreads in its own, a failover making a serving spread the home), each team's edge (its holder and standby changed under the same lock, judged against the servers as they stand, and a lock per team, held by a transaction, for its provider calls), the values of DNS-01 challenges servers asked to publish (each under a lease a store moves, what ran out forgotten in the same transaction), sealed environment variables, logs, each app's minutes (upsert), uptime checks (a minute claimed by insert-if-absent, the standing each moves and its outages under an advisory lock on the project), custom domains, bypass token digests, members and session and token digests (each session with when its GitHub account was made), cloud accounts with servers reserved under their limit (advisory lock), the activity log, idempotency keys with their sealed answers (insert-if-absent), GitHub App installations each linked to one team (insert-if-absent), each team's own bucket with its secret sealed (upsert), each team's billing on the hosted plan (upsert, and a lock per team held by a transaction, for the webhook, checkout and the quantity pass), each team's daily allowance of projects and servers (counted and taken under an advisory lock per team and kind), the agent rollout (compare-and-set on its revision), what each server's apps last wrote to its disk (upsert), what each server last said of the apps it serves (replaced whole, only by a word said later, under its row's lock), reports of abuse (one open report per project and reason, counted again by an upsert) and takedowns (the reputation check's a single conditional upsert, so a restore is never undone), folders uploaded to deploy (each deployed once, by a conditional update, its archive held only for a team with no bucket), each team's private networks (each change made to the network as its row lock holds it, a new one counted under an advisory lock per team), and the change feed between control planes (LISTEN and NOTIFY); with its migrations | `weft-domain`, `weft-ports` |
| `crates/adapters/posthog` (`weft-adapter-posthog`) | adapter | Analytics over PostHog's capture API: the control plane's events, in batches, by team; only when its operator sets a PostHog key | `weft-domain`, `weft-ports` |
| `crates/adapters/process` (`weft-adapter-process`) | adapter | CommandRunner and Runtime over `sh -c`: a build's commands with a time limit, and an app's processes on laptops and in tests | `weft-domain`, `weft-os`, `weft-ports` |
| `crates/adapters/route53` (`weft-adapter-route53`) | adapter | Dns over Amazon Route 53's API, its requests signed here with SigV4 (hmac, sha2) and its answers read with xmlparser: Weft's names published in the operator's own hosted zones, each one Weft keeps marked by a TXT record beside it, and the values of ACME's DNS-01 challenges in a marked TXT set, each change a batch that deletes exactly what it read, every other record left as it is | `weft-domain`, `weft-ports` |
| `crates/adapters/runc` (`weft-adapter-runc`) | adapter | Runtime over runc, or gVisor's runsc where a server asks for it: each app process in a container that sees the system's programs read-only and its own build, nothing else of the server (not the agent's token, not another app), in a network of its own that pasta joins to the server's, forwarding in only its port and out only a proxy the server names, so nothing on the server's loopback is in its reach, held to its memory, CPU and process limits in a cgroup (where the agent is not root, beside it in the cgroup systemd hands its unit), and snapshotted and restored with CRIU where the agent can, or, for an agent that is not root, run as root in a service of its own that answers only the agent's user and gives a container only that user's own build and toolchain, each reached with no link on the way and mounted as it was checked; and CommandRunner, each build command in a container and a network of its own the same way, seeing its own checkout, stopped with all it started at its time limit | `weft-domain`, `weft-folders`, `weft-os`, `weft-ports` |
| `crates/adapters/runc` (`weft-adapter-runc`) | adapter | Runtime over runc, or gVisor's runsc where a server asks for it: each app process in a container that sees the system's programs read-only and its own build, nothing else of the server (not the agent's token, not another app), in a network of its own that pasta joins to the server's, forwarding in only its port and out only a proxy the server names, so nothing on the server's loopback is in its reach, held to its memory, CPU and process limits in a cgroup (where the agent is not root, beside it in the cgroup systemd hands its unit), and snapshotted and restored with CRIU where the agent can, or, for an agent that is not root, run as root in a service of its own that answers only the agent's user and gives a container only that user's own build and toolchain, each reached with no link on the way and mounted as it was checked; and CommandRunner, each build command in a container and a network of its own the same way, seeing its own checkout, stopped with all it started at its time limit | `weft-domain`, `weft-os`, `weft-ports` |
| `crates/adapters/s3` (`weft-adapter-s3`) | adapter | ObjectStore and BlobStore over the S3 API (rusty-s3's signing, requests over ureq): a team's own bucket on AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2 or MinIO, under an optional prefix, each refusal named by the permission it lacks, and URLs signed for a client to put or fetch one blob itself | `weft-domain`, `weft-ports` |
| `crates/adapters/smtp` (`weft-adapter-smtp`) | adapter | Mailer over SMTP (lettre): alert mail through any provider's relay, with TLS from the start or upgraded with STARTTLS and never without, the relay's certificate checked against Mozilla's roots and any the operator adds, its password never shown | `weft-domain`, `weft-ports` |
| `crates/adapters/ssh` (`weft-adapter-ssh`) | adapter | RemoteShell over SSH (russh): runs commands and the install script on a server with its own key, and trusts the host key it first saw; held, on the control plane, to servers at public addresses | `weft-ports` |
| `crates/adapters/stripe` (`weft-adapter-stripe`) | adapter | BillingProvider over Stripe's REST API (form-encoded requests over ureq, no SDK, the API version pinned): the hosted plan's price read and checked, checkout sessions, subscriptions read as they are now and their quantity set, prorated, and links to Stripe's customer portal, with the operator's secret key, never shown | `weft-domain`, `weft-ports` |
| `crates/adapters/system` (`weft-adapter-system`) | adapter | Clock and Ids from the operating system: the wall clock, and ids from OS randomness | `weft-domain`, `weft-ports` |
| `crates/adapters/toolchains` (`weft-adapter-toolchains`) | adapter | Toolchains over nodejs.org's dist, the npm registry and GitHub's releases (ureq, sha2, flate2, tar): the Node a repository asks for, checked against its release's SHASUMS256.txt, and its package manager (with pnpm's program for the server, which its install script would put in place), checked against the registry's integrity and packageManager's hash, and Hugo or Zola from their GitHub releases (only the program taken from the archive), checked against Hugo's published sums, a sum Weft pins or GitHub's digest, each kept on the server until nothing has used it for a while; or read from a mirror in a folder | `weft-domain`, `weft-ports` |
| `crates/adapters/vercel` (`weft-adapter-vercel`) | adapter | Importer over Vercel's REST API: a project's repository, root directory, dashboard build settings, variables and domains, to move it to Weft | `weft-ports` |
| `crates/adapters/webrisk` (`weft-adapter-webrisk`) | adapter | UrlReputation over Google's Web Risk API (uris:search over ureq, no SDK): whether an app's address is listed as phishing, malware or unwanted software, asked with the operator's API key in a header, never in a URL, a log or Debug output | `weft-domain`, `weft-ports` |
| `crates/application` (`weft-application`) | application | Use cases over the domain and ports: projects, deployments (promote, rollback), members and tokens (an agent's held to one project), apps' own keys, builds leased to agents and run on servers (and built again, from the same commit, on a server that lacks one), a deploy built ahead on one of the team's build servers and handed over in its bucket (its job held while its prebuild runs, failed with it, and taken by its app's server once it is done), a deploy from a folder the CLI packed (its upload sent to the team's bucket by a signed URL or held by the control plane, deployed once by a compare-and-set before its revision is made, fetched by its build's server, and removed once its build ends or the sweep finds it stale), apps placed on the server with the most free memory, a server going offline and coming back told to its team once each, apps moved between a team's servers one at a time as a server drains (booked, staged, handed over and switched as its agents report, cancelled when they do not), a failed server's apps started at once on its team's other servers, each by a compare-and-set, once its agent is quiet and its router does not answer, the autoscaler adding servers in a connected cloud as apps fill the pool or keep a server busy (its CPU, an app answering slower, or the trend of its requests), and moving an app off a busy server to a quiet one, up to a limit never set below the servers it runs, with what that limit costs a month and a word when it is near, Weft's names in DNS brought to where apps run, the record each custom domain needs to reach production, each production checked from outside once a minute and its going down and coming back logged once each, a change to a project's variables deploying again what each environment it touches runs, which deploy configuration wins, checking storage credentials, a project's blobs in its team's bucket (URLs signed for one file, listings by path), installing Weft on a connected server over SSH, and on a server Weft made by its first boot, locked down, each server's agent moved to the release in stages, halted by the kill switch or a server that goes back, and the hosted plan: one checkout per team, Stripe's word read afresh under the team's lock, the quantity kept to its servers, and builds past the first live app and servers past two held for a card; and a team of one's own only for a GitHub account old enough, and each team's projects and servers held to a daily allowance, a slot given back when the add is refused; and outbound Standard Webhooks for team lifecycle events (subscriptions, sealed secrets, delivery with backoff, decision 0209) | `weft-domain`, `weft-ports` |
| `crates/contracts` (`weft-contracts`) | contracts | The one contract: every operation the platform offers and the types on the wire, which the API, CLI and MCP are checked against, and the OpenAPI document made from them | `weft-domain` |
| `crates/domain` (`weft-domain`) | domain | Entities and rules with no I/O: names and hostnames, the names each app answers on Weft's domains and the DNS zone that points them at its servers (public addresses only), the one record a custom domain needs at its own DNS provider (its zone from the Public Suffix List), ids, the app lifecycle table, when a project's previews and production freeze, whether each app a server serves runs, idles, sleeps or wakes and how many more fit in what its apps leave free, the production alias, what a change to a project's variables deploys again, each project's production branch and whether a deploy was made as production's or a preview, what each deployment runs as its build found it, the Node release and package manager a repository's version ranges ask for, and the Hugo or Zola release a build's variables name, placement, which of a team's servers may hold its edge address and which hold it, the ports apps listen on and the firewall rules that close them to all but their server, what a server Weft made is locked down with (its firewall, SSH, updates and kernel settings), a server's phases from reservation to removal, an app's move between servers and its phases, when a server has failed and where its apps start again, how many replicas an app runs, when production is down by its uptime checks, preview access, who may link a GitHub App installation, what an agent token reaches, a background job's deliveries and backoff and what an app's own key may do, and routing (vercel.json's, the Build Output API's, and the functions in a project's `api/`, found as Vercel finds them), image requests and remote image patterns, analytics events, the hosted plan (what a month costs by servers, what Stripe's standing means, and when a team needs a card), how old a GitHub account must be for a team of its own and a team's daily allowance of projects and servers, bucket keys and the least-privilege policy for a bucket's key, a report of abuse read back to the project its address names, a takedown and what it says to the team, a name that reads like a brand's sign-in page and when an app's address is due a reputation check, and HTTP's rules for what a browser takes and already has | nothing |
| `crates/features` (`weft-features`) | features | Runs the user promises in specs/features (Cucumber, as one test) against the real control plane, CLI and use cases, with fakes for the outside world; and holds what the CLI prints and the API answers as snapshots, word for word | nothing |
| `crates/folders` (`weft-folders`) | folders | Folders a repository, a build or an app wrote, touched one way: gone into by descriptors, each folder opened from the one above it and never through a link, however deep (no recursion, a bounded number held open); removed whole whatever modes they were given, copied, handed to a user and listed so, and a file in one read to a limit, written and renamed so | nothing |
| `crates/fuzz` (`weft-fuzz`) | fuzz | Fuzz targets for every parser of what reaches Weft from outside (the router's PROXY header, URL paths and query parameters; route patterns and the values a request or deploy file carries; every deploy file format; the agent's protocol, release sums and uploaded folders), each a promise any input must keep, run over their seeds by every affected run and by cargo-fuzz on demand | `weft-adapter-config-dockerfile`, `weft-adapter-config-procfile`, `weft-adapter-config-vercel`, `weft-adapter-fakes`, `weft-adapter-frameworks`, `weft-agent`, `weft-contracts`, `weft-domain`, `weft-ports`, `weft-router`, `weft-testkit` |
| `crates/fuzz` (`weft-fuzz`) | fuzz | Fuzz targets for every parser of what reaches Weft from outside (the router's PROXY header, URL paths and query parameters; route patterns and the values a request or deploy file carries; every deploy file format; the agent's protocol, release sums and uploaded folders; and a datagram sent to Weft's own name server), each a promise any input must keep, run over their seeds by every affected run and by cargo-fuzz on demand | `weft-adapter-config-dockerfile`, `weft-adapter-config-procfile`, `weft-adapter-config-vercel`, `weft-adapter-fakes`, `weft-adapter-frameworks`, `weft-adapter-nameserver`, `weft-agent`, `weft-contracts`, `weft-domain`, `weft-ports`, `weft-router`, `weft-testkit` |
| `crates/load` (`weft-load`) | tool | The load suite's own client: times HTTP requests one after another or many at once on kept-alive connections (latency), or all at once on fresh ones (a storm), and says their quantiles, for tools/load-test.sh to hold the router's overhead and a wake storm to the PRD's targets | nothing |
| `crates/os` (`weft-os`) | support | What the adapters and bins share of the operating system they run on: a private folder of their own in a folder others can write in, made exclusively under a name nobody can guess, and gone once it is dropped | nothing |
| `crates/os` (`weft-os`) | support | What the adapters and bins share of the operating system they run on: another program waited on for no longer than a limit, stopped at it with everything it started, and the file a process's output goes to, read in whole lines as it grows and held to a size on the disk | nothing |
| `crates/ports` (`weft-ports`) | ports | The traits the application needs from the outside world: AbuseStore, ActivityStore, AlertStore, AllowanceStore, Analytics, AppStateStore, BackgroundJobStore, BillingProvider, BillingStore, BlobStore, BuildCache, CertificateAuthority, ChallengeStore, ChangeFeed, Clock, CloudStore, ComputeProvider, ConfigSource, DeploymentStore, DiskWriteStore, Dns, EdgeStore, FrameworkDetector, GitHubApp, GitHubSignIn, IdempotencyStore, Ids, InstallationStore, ImageFetcher, ImageOptimizer, Importer, JobQueue, KeyedRevisions, KeyedServers, Buckets, Mailer, MoveStore, NetworkStore, ObjectStore, ProjectStore, RemoteShell, RepoFiles, RolloutStore, Runtime, SealedValues, ServerStore, Source, SpreadStore, StorageStore, CommandRunner, Toolchains, UploadStore, UptimeProbe, UptimeStore, UrlReputation, and one per capability as it arrives | `weft-domain` |
| `crates/testkit` (`weft-testkit`) | testkit | Port contract suites every adapter and fake must pass, plus test helpers: a reactor-free block_on, temporary directories, a vendor that redirects elsewhere, and a recorder of what code says through tracing | `weft-domain`, `weft-ports` |
| `xtask` (`xtask`) | tool | The gate runner: formatting, lints, architecture, file sizes, the crate map, tests, licences and TLA+ specs, the same locally and in CI | nothing |

Generated from `cargo metadata` and `architecture.json` by `cargo xtask map --write`; a crate's line is the `description` in its `Cargo.toml`.
<!-- weft:crates:end -->

Planned layout (PRD, "Repo layout"): `crates/` holds domain, application, ports, contracts, adapters (one crate
per vendor, plus `fakes`), frameworks, telemetry and testkit; `bins/` holds control-plane, agent, router and
cli; `web/` the pnpm workspace (the marketing site `web/site`, the dashboard `web/dashboard`, its controls `web/ui`, the API's TypeScript `web/sdk`, and `web/app-sdk`, `@weft/app`, the SDK apps import, published to npm); `ee/` hosted-only crates (none until ee/ has its own license: hosted billing and abuse controls are public crates under FSL, turned on by the operator's settings, decision 0087); `specs/tla` and
`specs/features`; `install/`, `skills/`, `docs/`. A crate is added to the workspace when it gets its first code,
never as an empty shell.

## Architecture

Hexagonal, enforced by machines, so reviews can be about intent. `architecture.json` gives every crate a layer
and every layer what it may depend on; `cargo xtask check` reads `cargo metadata` and fails on any declared
dependency the file does not allow. Cargo refuses an undeclared dependency, so checking declarations is
checking the code. The pnpm workspace in `web/` is held to the same file: its `packages` section names each package, the
workspace packages it may use and the files outside its folder it may read, and the check reads every package.json and
import against it (decision 0127). `std` is always available, so the pure layers (domain, ports, application, contracts) also
list `forbiddenCode` (`std::fs`, `std::net`, `std::process`, `std::env`, `SystemTime::now`, `Instant::now`,
`thread::sleep`, `tokio::`, printing), which the check finds in their non-test code.

| Layer | May depend on | May not depend on |
| --- | --- | --- |
| `domain` | std, small pure crates (serde, thiserror) | tokio, any I/O crate, adapters |
| `ports` | `domain` | adapters |
| `application` | `domain`, `ports` | adapters, bins, vendor crates |
| `contracts` | `domain` | everything else |
| `adapter` | `ports`, `domain`, vendor crates | other adapters, bins |
| `fake` (`weft-adapter-fakes`) | `ports`, `domain`; any layer's tests may use it | vendor crates |
| `bin` | everything above, wired at the composition root | other bins |
| `ee` | public crates | nothing public may depend on `ee` |

- **Every vendor behind a port.** A port is a trait in `ports` with an in-memory fake in `adapters/fakes` and a
  contract suite in `testkit` that the fake and every real adapter pass unchanged. Vendor SDKs (the `vendors`
  list in `architecture.json`) may be imported only by adapters.
- **State machines are data.** Transition tables live in `domain`, mirrored 1:1 by the TLA+ specs, and a
  conformance test fails if the two differ. Enums and typestate make illegal states unrepresentable.
- **One contract, many surfaces.** Every operation is listed once in `weft_contracts::OPERATIONS` (id,
  route, inputs, CLI words, MCP tool). The control plane's and the CLI's parity tests fail if they lack one,
  so a UI-only or CLI-only action cannot land. `weft mcp` serves every operation as an MCP tool with no code
  per operation (its schema, method, path and body come from the contract). The TS SDK joins when the
  dashboard does. A new operation starts as an entry there, with a line in `weft_contracts::answers::ANSWERS`
  saying what it answers: the OpenAPI document (`docs/openapi.json`, served at `/v1/openapi.json`) is made from
  both, and every answer the control plane's tests and the features get is held to it, field by field.
- **Errors.** `thiserror` in libraries, `anyhow` only in bins. No `unwrap`, `expect`, `panic!`, `todo!`, or
  unchecked indexing outside tests: clippy denies them (`Cargo.toml` `[workspace.lints]`, `.unslop/clippy.toml`).
  `weft-testkit` alone lifts them, because it is test code and a broken contract must fail loudly.
- **No unsafe.** `unsafe_code` is forbidden workspace-wide; an exception needs a per-crate allow with a written
  safety note and the maintainer's agreement.
- **Idempotent, observable jobs.** Every job has an idempotency key, a `tracing` span and a telemetry event
  (decision 0172): the application reaches the job queue only through `Traced`, which the Rust rule pack holds.
- **Config is declarative.** `platform.json` per project, schema-validated; secrets only through the
  environment, never in code or in a committed file (the static checks scan for credential shapes).
- **Migrations expand, then contract** (decision 0112): a migration only widens what the release before it may do, and
  what narrows it (a drop, a rename, a new constraint) waits for a later one that says `-- contract: <release>`;
  a migration `main` has is never edited. `cargo xtask check` holds the first, the affected gates the second.
- **Small files, one job each.** Under 400 lines (`.rs`, `.ts`, `.tsx`, `.tla`, `.astro`, `.mjs`), enforced. Split by
  responsibility before a file takes on a second job; tests for a large module go in a sibling
  `<module>_tests.rs` included with `#[path]`.

## From a feature to main

We build to the standard the PRD sets, learned from Unslop: scenarios first, models before races, declared
homes, ports and contracts, small files, a test for every claim, and proof by running it. These steps happen
in this order, every time. None is optional because a change feels small or urgent.

1. **Say what changes for the user, before any code.** A user-facing behaviour starts as a scenario in a
   `.feature` file in `specs/features`, in the user's words (Given, When, Then). A scenario whose surface does
   not exist yet is tagged `@pending`, and nothing else is. Anything not user-facing starts as a failing test.
2. **Model what can happen at once, before building it.** When two processes, servers, people or programs can
   act on the same thing at the same time (lifecycle and wake, alias swap, auth sessions, agent rollout, the
   autoscaler, the job queue), write it in TLA+ in `specs/tla` first: what must never happen as invariants,
   what must eventually happen as properties. Keep a `must-fail` config of each naive or previous version
   (`<Name>MC.must-fail.cfg`, `<Name>MC.must-fail-<what>.cfg`) so the check has teeth. A race TLC finds becomes a test that fails for its reason before it is fixed. List the
   spec and its claims in `specs/README.md`.
3. **Find its home in `architecture.json`, first.** The crate that owns the domain. A new crate is declared
   (layer, `description` in its `Cargo.toml`) before its code exists. A new vendor gets a port, an adapter
   crate that alone imports it, a `vendors` entry and a contract suite every adapter passes. Then
   `cargo xtask map --write`: CI fails on a stale map.
4. **Small files, one job each.** Under 400 lines. The domain stays apart from the wire (HTTP, CLI, agent
   protocol) and from storage (a port and its adapters). Search for what exists before writing logic; delete
   what stops being used.
5. **Build it behind the port.** Tests beside the code at the lowest level that proves each claim (table
   below), a contract suite run over every adapter, fakes standing in for the outside world.
6. **Run the gates.** `cargo xtask gates`. After a change to a spec or a state table, `cargo xtask specs` too.
   For anything a browser shows, the Playwright features as well.
7. **Test it end to end by hand**, the way a user or an agent would meet it: the real binaries wired together
   (control plane, agent, router, CLI), through the whole flow, reading every answer. Screens get looked at, at
   desktop and phone widths, before they are called done. For what a program uses (an agent on the MCP server,
   a script on the API), drive the real program once. The core flows are scripted in `docs/e2e.md`: run the
   ones a change touches, and record the run there.
8. **Commit one change**, with a message that says why. In the same commit, fix any doc the change makes untrue:
   this file (the map is generated), `README.md`, `specs/README.md`, `docs/`. A change to what a user can do (a
   scenario in `specs/features`, an operation in the contract's catalog) adds its line under `## Unreleased` in
   `CHANGELOG.md`, in the user's words; the gates refuse it otherwise (decision 0110).
9. **Open a pull request.** Run the gates locally, push the work branch, and say in the pull request what a person will
   notice, what now holds it, and what was run by hand. Work through every comment until the review passes: fix it, or
   say why not. A change after the pass is read again. The questions no gate can ask are `REVIEW.md`, "Security review":
   answer them of your own change before you put it up. **What a person sees passes a design review too**, beside the
   code's, before it merges: every new page or screen, and every change to how one looks or reads (`web/site`,
   `web/dashboard`, `web/ui`). It is judged on screenshots at 1280px and 375px next to the homepage, by the questions in
   `REVIEW.md`, "Design review". A page that would be as true under another company's name goes back.
10. **Walk what will land, not only the branch.** Put the newest `main` and every pull request about to be merged
    together in one tree, build the real binaries, and use what each one adds or changes in full: the way it is meant to
    go, each way it can be refused, and what stood beside it before. A feature that cannot be walked yet does not go out.
    Run `cargo xtask check` on that tree again right before each merge, joined with `main` as it is then: a pull request's
    CI read `main` as it was when it ran, and a check one brings may refuse what the other did.
11. **Merge**, by squash, with the review passed, CI green on the newest commit and `main` green. A merge to `main`
    deploys the control plane, the dashboard and weft.sh once its CI passes (`deploy.yml`): `tools/ci-wait.sh` waits for
    that run, then see that the deploy is green and its feature answers there. A red `main` is fixed or reverted before
    anything else lands. A gate is never bypassed; the only override is a logged break-glass by two maintainers.
12. **Release.** Servers get the agent and the router from a release and not from `main`, so what they run goes out here
    for the first time. On the commit to be released: the core flows in `docs/e2e.md` and every line under
    `## Unreleased` in `CHANGELOG.md` used by hand, the heavy suites a release waits on (decision 0174), and a rehearsal
    of the Release workflow. Then the release, the hosted server watched first as it takes it.

## Testing standards

Each kind of test has one job. Prove a thing at the lowest level that can prove it.

| Level | What it proves | Where it lives | Runs |
| --- | --- | --- | --- |
| Formal | No interleaving breaks an invariant | `specs/tla`, checked by TLC | Every CI run (seconds) |
| Spec conformance | Code transition tables equal the model's | Tests in `domain` that read `specs/tla` | Every CI run |
| Unit | One module's logic | `#[cfg(test)]` beside the code | Every CI run |
| Property | Invariants over generated inputs (parsing, state machines, placement) | `proptest` beside the code | Every CI run |
| Snapshot | What the CLI prints and the API answers, word for word (insta, decision 0122) | `crates/features/src/snapshots.rs`, held in `src/snapshots/` | Every CI run that can affect them |
| Contract | Every adapter of a port behaves the same | Suites in `crates/testkit`, run once per adapter | Fakes and Postgres every affected run; other real vendors on demand |
| Behaviour | A user promise holds | `specs/features/*.feature`, steps in `crates/features` (cucumber-rs; Playwright for UI) | Every CI run that can affect them, against the real control plane and CLI with fakes behind them |
| Integration | SSH install → agent → build → route → freeze → wake on real VMs | The VM matrix, `tools/vm-test.sh` (decision 0124) | On demand, then before release |

- **Test through the public interface**: a crate's `lib.rs` exports, an HTTP route, the CLI.
- **No vendor in a test.** Use the fakes. Real S3, SSH and cloud APIs run only in the on-demand contract job.
  Postgres is the one exception (decision 0004): its adapter runs the same contracts on a throwaway local
  server, because the guarantees the models need are its locks.
- **A new adapter passes the port's contract unchanged**: one line, `weft_testkit::object_store_contract!(make())`,
  generates a `#[test]` per case. If the contract must change, it changes for every
  adapter in the same commit.
- **A bug fix starts with a test that fails for the bug's reason.**
- **Name a test for what the thing does**, in plain words: `refuses_a_preview_for_someone_outside_the_org`.
- **Time and ids are injected** (a `Clock` port, an id generator). No sleeps; wait on a condition.
- **Never skip, delete, `#[ignore]` or loosen a test to get green.** `@pending` marks a scenario whose surface
  does not exist yet, and nothing else.
- **A security claim needs a test that tries the attack**: the forged header, the other tenant's token, the
  revoked session.
- **Doc examples are not run** (`doctest = false` keeps CI fast); put examples in tests.

## Quality gates

| Gate | Pre-commit hook | CI (pull request and `main`) |
| --- | --- | --- |
| rustfmt | Yes | Yes |
| Architecture (dependencies, the pnpm workspace's packages and imports, and no I/O calls in pure layers), file sizes, crate map, secret scan, migration lint, Astro scoped CSS vs static template, what weft.sh and its tools' answers say and are drawn with (`xtask/src/site_copy.rs`: empty words, em dashes, decision numbers, an API route on a page for people, a marketplace that offers what nothing can install yet, one closing title for two pages, a colour, token or font weight the site does not have), an element's rule outside a layer where Tailwind is used, and each check made for a hole a review found (a file in `xtask/src/security/`: the build finds it, so adding the file is all it takes) (`cargo xtask check`) | Yes | Yes |
| Rust rule pack (`.unslop/`, decision 0130, in `cargo xtask check`): ast-grep's rules, each against its cases, then every Rust file: a value named as a secret in what prints or logs (the log-redaction lint), a lock taken again inside the block of the condition that holds it, a write to the job queue around its traced wrapper; an exception is a `// ast-grep-ignore: <rule>` that says why | Yes | Yes |
| No migration the base has edited or removed (decision 0112) | | Yes |
| clippy with `-D warnings` and the deny lints | Yes | Affected crates |
| Unit, property, contract (fakes, and Postgres on a throwaway server), conformance tests (nextest) | | Affected crates |
| Cucumber features in `specs/features` (one nextest test in `weft-features`) | | When a scenario or anything the runner uses changed |
| Coverage (decision 0113): each gated crate's own tests run at least 90% of its lines (domain, application) or 75% (adapters), cargo-llvm-cov, last, in place of those crates' plain test run | | The gated crates a change has files of; every one with no base |
| Changelog (decision 0110): `CHANGELOG.md`'s shape in `cargo xtask check`; a change to a scenario or the contract's catalog with no change to it fails the run | Its shape | Yes |
| Semgrep with Weft's own rules (`.semgrep/`, decision 0119): a secret in a derived `Debug`, a blocking call in async code, TLS checks off, shell or SQL built from values, a world-writable mode, randomness not from the OS, a secret compared with `==`, a workflow running what a pull request wrote, HTML from a string; an exception is a `nosemgrep` that says why | | The files a change touches that it reads, beside clippy and the tests; every file, and each rule against its fixture, when `.semgrep/` or `.semgrepignore` changed |
| cargo-deny: licences, advisories (cargo-audit's RustSec database, decision 0119), bans, sources | | When a manifest changed |
| cargo-machete: no crate declares a dependency it never uses (decision 0126) | | Yes |
| Clean build time (decision 0163): this tree and its base built from nothing, one after the other on one runner; more than a tenth longer needs a maintainer's sign-off, a `Build-time-signed-off-by: <who>, <why>` trailer on a push to main (an agent writes it only with the maintainer's word for that change) or the `build-time-signed-off` label on a pull request | | In `build-time.yml`, beside CI, when a manifest, `Cargo.lock`, `rust-toolchain.toml` or `.cargo/` changed |
| TLA+ model check, including every `must-fail` config breaking | | The models a changed spec reaches (`xtask/src/specs.rs`), and `CloudLimit` when `.github/workflows/ci.yml` or `xtask/` changed; every model when `tools/check-specs.sh` changed |
| Dashboard (`web/sdk`, `web/ui`, `web/dashboard`, decision 0042): the SDK's and `web/ui`'s tests, every package's types, the static build, the browser features in `specs/features/dashboard/` (Playwright against the real control plane, in three shards, axe at desktop and phone widths, no sideways scroll, plus WEF-84 guardrails: UA buttons, controls drawn as their classes say, XHR 4xx/5xx, console/`pageerror`, five-width overflow, list/picker alignment via `@weft/guardrails`), the JavaScript budget | | When those, the contract, the control plane's HTTP layer, the GitHub, Hetzner, Vercel and S3 stand-ins, what the web packages share, or how the web gates run changed |
| Web lint (decision 0128): ESLint (JavaScript's, typescript-eslint's, Astro's and React's hooks rules), Prettier's layout and Unslop's TypeScript rule packs (`unslop check`, `web/unslop.config.json`, decision 0129) on every web package, `pnpm --dir web run lint`, beside clippy and the tests as Semgrep is | When the commit holds a file in `web/` | When anything in `web/` or how the web gates run changed |
| App SDK (`web/app-sdk`, decision 0105): its tests (its routes held to the contract's), its types and the declarations it ships checked as an app would import them, and what `npm pack` would publish | | When `web/app-sdk/`, `web/sdk/src/operations.ts`, what the web packages share, or how the web gates run changed |
| Marketing site (`web/site`) and the docs it renders at /docs: build, the scenarios in `specs/features/site/` (Playwright: every call to action sends its event, copy rules, attribution, every link in the guides leads somewhere, axe at desktop and phone widths, no sideways scroll, plus WEF-84 guardrails via `@weft/guardrails`), Lighthouse as a phone (performance and accessibility ≥ 95, LCP < 1.5 s) on every page a change can move: a guide alone moves only the page it renders at, `README.md` moves `/docs`, the agent skill (served as text) none (`xtask/src/site.rs`) | | When `web/`, `specs/features/site/`, `skills/`, `docs/guide.md`, `docs/self-hosting.md`, `README.md`, or how the web gates run changed |

"Affected crates" means the crates a change touches and every crate that depends on them, tests included.
A change to a global input runs everything: `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `rustfmt.toml`,
`.cargo/`, `.unslop/`, `.github/workflows/ci.yml`, `xtask/`, except the web gates and TLC, which a Rust-wide input
leaves alone: they build with Node, and TLC reads the specs and nothing else. How the web gates run is `ci.yml` and
the part of xtask that runs them (`gates.rs`, `site.rs`, `dashboard.rs`, `app_sdk.rs`, `web_rules.rs`,
`background.rs`; `web_lint.rs` runs the web lint alone), not its fuzz, mutants or coverage commands; of those, the
files that run web gates alone (`site.rs`, `dashboard.rs`, `app_sdk.rs`, `web_rules.rs`, `web_lint.rs`) change nothing
a Rust test sees, so they run xtask's own tests and the web gates, not every crate's. A change to a static rule
(`.unslop/ast-grep`, xtask's checks) runs xtask's tests and no crate's, as every run holds every file to it anyway; a
new check's file joins that list. GitHub's other workflows and `.github/deploy` run the tests that read them.
`xtask/src/affected.rs` holds those lists; a crate that reads files outside its own directory at compile time is
listed there too (`READ_BY`), so a change to `specs/tla` reruns the domain's conformance test.

The heavy suites run on demand in `.github/workflows/heavy.yml`, never on a push and never scheduled until the
maintainer agrees to a schedule (decision 0114): the domain's mutation score (cargo-mutants, at least 70%), every
fuzz target for 20 minutes (cargo-fuzz, decision 0117; each target's seeds and every input a fuzzer found run on every
affected run, in `weft-fuzz`'s own test), the upgrade test, which installs the two releases before, upgrades to this
one and goes back to the one before with every visitor answered (`tools/upgrade-test.sh`, decisions 0116 and 0175; its
scenarios are `specs/features/upgrades.feature`, tagged `@upgrade`, which
the features runner leaves to it), and the load suite, which holds the PRD's targets on release binaries (router
overhead, a wake storm, the agent's memory; `tools/load-test.sh`, decision 0118, its scenario `@load` in
`specs/features/targets.feature`), the cost suite, which prices what forty busy servers cost the control plane and its
Postgres, under the PRD's $0.25 a server a month (`tools/cost-test.sh`, decision 0162, its scenario `@cost` in
`specs/features/cost.feature`), ZAP's scan of the API with the operator's token, the dashboard and what the router
serves, failing on any alert of medium risk or more that `tools/zap/accepted.tsv` does not accept with a reason
(`tools/zap-scan.sh`, decision 0120), the chaos suite, which stops the control plane, takes the bucket out of reach,
cuts the server off and restarts it with every app serving (`tools/chaos-test.sh`, decision 0121, its scenario `@chaos`
in `specs/features/chaos.feature`), the timed setup scenarios, each on a fresh runner of its own: a server connected over
SSH running its agent in under 2 minutes, one serving a Next.js app built on it from nothing in under 5 and a change to
it in under 3 more, and self-hosting reaching a first deploy in under 10, the last two on an arm64 runner as well
(`tools/timed-test.sh`, decision 0123, its scenarios `@timed` in `specs/features/timed.feature`), the VM matrix, a fresh machine of each
supported system booted from its own cloud image, on x86-64 and on GitHub's arm64 runner, and taken from an install over SSH to a frozen app woken
(`tools/vm-test.sh`, decision 0124, its scenario `@vms` in `specs/features/vms.feature`), the vercel.json conformance
corpus, every folder holding a vercel.json in the public repositories `tools/conformance/sources.tsv` pins, each deployed
with no edits in ten parts and judged together, failing on any entry `tools/conformance/deployed.txt` lists that did not
deploy (`tools/conformance-test.sh`, decision 0131, its scenario
`@conformance` in `specs/features/conformance.feature`), the lockfile against
RustSec's advisories as they are today, and the Zola pins, every Zola archive an agent would fetch that GitHub keeps no
digest of summed again as GitHub serves it and held to `zola.sums` (`tools/program-pins.sh`, decision 0157). Each runs alone with `-f 'inputs[suites]=<name>'`. A release waits on three
of them passing on its own commit: conformance, upgrade and load (decision 0174). Real-vendor contracts run on demand in
`.github/workflows/vendors.yml` (decision 0125): each port's contract, unchanged, behind a cargo feature of its adapter,
against the real vendor the maintainer's secrets name (`-f 'inputs[vendors]=openssh bucket'`), each case in a place of its own
that the run removes; OpenSSH needs no secret.

## CI budget

CI minutes are a cost we keep as low as possible without lowering the bar. CI confirms; it does not discover.

- Legs side by side, each a runner of its own (`xtask/src/legs.rs`, decisions 0208 and 0215): `lint` (every gate that
  runs no Rust test and no browser), `rust` (the crates' tests, in two parts), `containers`, `coverage`, `site`, and
  `dashboard` (two runners of three shards each, split scenario by scenario, `web/dashboard/tests/shards.mjs`). `cargo
  xtask plan --base <commit>` says once which of them the change reaches, and the rest do not start. The required job
  is still named `gates`, for the ruleset that requires `gates` and `signed`: it always runs, and passes a skipped leg
  only where the plan said `false`. A new leg is judged there, or `cargo xtask check` fails. The rust step has eighteen
  minutes when it runs crate tests, fourteen otherwise, and its job twenty-five, so that a green run is never killed
  for the time its caches take (run 50892613474); the check holds both floors. A laptop still runs every gate in one
  process (`cargo xtask gates` / `affected`). Linux jobs take `vars.WEFT_LINUX_RUNNER` when set, else `ubuntu-latest`.
- Beside CI on a pull request only `cla.yml`, a two-minute job that reads no code: whether the author signed `CLA.md`
  (decision 0110), and, for a change to what the build compiles with (a manifest, `Cargo.lock`, the toolchain,
  `.cargo/`), `build-time.yml`: two clean builds, about eight minutes (decision 0163). On `main`, `deploy-build.yml`
  builds what weft.sh runs beside CI, and `deploy.yml` ships it once CI is green (decision 0215).
- Deploying and releasing hold keys, so they follow rules of their own, all held by `cargo xtask check`: an action is
  named by its commit, a checkout keeps no token, a secret goes to the one step that uses it, and no job that can reach
  a key runs a dependency's code or restores a cache. A change to a workflow says in its commit how long it takes on
  GitHub, before and after.
- Coverage measures only the gated crates a change has files of, in a leg of its own, in place of their plain test run.
- Only what a change affects runs (`cargo xtask ci --base <commit>`, see "Quality gates"). The base is the
  pull request's base, or the newest commit on `main` whose run passed, so the changes of a run cancelled by the
  next push, or of a red one, are checked by the next run rather than never; CI fetches only that one commit,
  never the history. An unknown base runs everything. Nothing is skipped because it is slow: it is skipped only because its inputs
  did not change.
- Runs on pushes to `main` and on pull requests only; work-branch pushes run nothing. Run
  `cargo xtask affected` (or `gates`) before pushing.
- `concurrency` cancels a superseded run on the same branch.
- Changes that touch only markdown outside `docs/` (`**/*.md`) do not start CI, except `CLAUDE.md`, whose map is
  checked, `CHANGELOG.md`, whose shape is checked, `skills/`, whose agent skill the CLI's tests hold to the contract,
  the other copy whose words the static checks read (`CONTRIBUTING.md`, `ROADMAP.md`, `README.md`, `.md` under
  `web/site/src/` and `web/dashboard/src/`; `xtask/src/licence_words.rs`), and everything under `docs/` (its words read
  the same way, the guides weft.sh renders at /docs, decision 0104, and `docs/openapi.json`, which a test holds to the
  contract). Those words are read in every run; only what weft.sh renders or serves builds the site.
- Caches: the pinned toolchain (`rust-toolchain.toml`), Rust dependencies and the TLC jar come from caches;
  dependencies are saved only from `main`. Tools come as prebuilt binaries (`taiki-e/install-action`), never
  `cargo install` in CI. Never build with the runner's floating stable: see "Known fixes".
- No scheduled workflow without the maintainer's agreement. Heavy suites go to `workflow_dispatch` first.
- GitHub bills each job rounded up to a whole minute, so the target is every run under one minute. A change
  that adds more than 30 seconds to a warm run says why in its commit message.

## Decisions

Recorded in `docs/decisions/` (one file each, numbered). Open questions from the PRD that a decision settles
are answered there, never silently in code.
