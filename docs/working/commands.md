# Commands

Every command and tool of this repo. `CLAUDE.md` has the few a change needs; find another here with `grep`.

```sh
cargo xtask gates          # every gate on every crate: green here means green in CI
cargo xtask affected       # the gates on what changed since origin/main, as CI runs them: to repeat its answer here, not before each push
tools/factory/gates.sh --database cargo nextest run -p weft-adapter-postgres   # one command with the throwaway Postgres the gates use, its address in WEFT_TEST_DATABASE_URL, removed afterwards; the control plane's: `-p weft-control-plane database_trips_tests::`
cargo xtask check          # static checks only, no compiling (seconds): the layout of Rust files, architecture, file sizes, crate map, secrets, the Rust rule pack
cargo xtask plan --base origin/main   # which of CI's legs a change starts, as ci.yml asks it (decision 0215)
cargo xtask pre-commit     # formatting, static checks, clippy, and the web lint when a web file is staged: what the git hook runs
cargo xtask map --write    # rewrite the crate map below from Cargo.toml descriptions and architecture.json
cargo run -p weft-cli -- reference > skills/weft/reference.md   # after changing an operation: a test holds it
WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript   # after changing an operation: web/sdk's list of them, held by a test
WEFT_WRITE=1 cargo nextest run -p weft-contracts openapi   # after changing an operation or what one answers: docs/openapi.json, held by a test
WEFT_WRITE=1 cargo nextest run -p weft-contracts site_marketplace   # after changing the marketplace catalog: web/site's held JSON for /marketplace
cargo xtask scenarios      # which scenarios of specs/features the change since origin/main (`--base <commit>`) adds or edits, and after them some that use a step whose code it changes (at most 12 of `weft-features` and 4 of the dashboard): `file:line name`, one a line; what is left out is said on stderr
cargo xtask specs          # TLC on every TLA+ model in specs/tla (needs Java 11+)
tools/check-specs.sh --drop <Name>MC   # each guard and each condition of an IF of <Name>.tla taken away once: those whose loss no claim of any config that must hold notices, and those whose run took longer than TLC_LIMIT (60 seconds), a list to read and no verdict (needs Java 11+ and Python; TLC_JOBS runs at once, else one a processor). CI only runs its test, when tools/drop-rules/ or tools/check-specs.sh changed
cargo xtask coverage       # each gated crate's own tests measured against its layer's floor; name crates to measure only them
cargo xtask mutants        # the domain's mutation score, held to 70% (hours: `--shard k/n` runs a part; decision 0114)
cargo xtask shake          # the Rust tests the change since origin/main (`--base <commit>`) adds or edits, the `weft-features` scenarios `cargo xtask scenarios` names for it and the tests of scripts under tools/ it adds or edits, or one test (`--test <name>`), or some scenarios (`--scenario <file>:<line>`, as often as you like), ten runs each beside ten endless loops a processor: which of them fail on a busy machine (45 seconds, in equal parts for the kinds there are, or until the first of it came to its end, and of the scripts' tests, which run side by side, each; three minutes at most; after the build; Linux); before that, those Rust tests of one program together in one process, and each alone with the clock 0.7 seconds later from one of its looks at it on (30 seconds at most, on Linux), and each once with the first `rename` and the first `accept4` of each of its threads held up for 0.7 seconds (60 seconds at most; needs `strace`, and says so where there is none)
cargo xtask shake --test <name>   # of `weft-adapter-runc`, whose tests make real containers: the same, each as root (as it is, or through `sudo -n`; the build is not), after a look for runc, pasta and root, and for CRIU, systemd or gVisor where the test needs one. However it ends, its processes, cgroups and folder go with it and nobody else's do (xtask/src/shake_containers.sh), so two may run at once. One that a macro makes there is not run
cargo xtask shake --containers   # the tests of `weft-adapter-runc` that the change since origin/main (`--base <commit>`) itself adds or edits, all of them the same way: ten runs, or as many as fit in three minutes; one that never came to its end is red, whatever the others did. The others of the files it changes are counted and not run; one that needs CRIU, systemd or gVisor where there is none is left out by name, and refused in CI
cargo xtask shake --dashboard   # the same for the dashboard's scenarios, chosen by `--base` or `--scenario`: it builds what they need, then ten runs, or as many as fit in three minutes, each on a new control plane (again.mjs, below), beside one endless loop a processor; needs pnpm and a Chrome
cargo xtask shake --script <file>   # the same for one test of a script under tools/ alone, and without a build: a `_test.sh` or `_test.py` in tools/lib or tools/factory, or one of node's `*.test.mjs` that `web/` does not run; one that never came to its end in the three minutes is named as not tried, and is not red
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
sudo env "PATH=$PATH" tools/walk.sh steps   # all of Weft on this machine, used as people, their agents and a browser do: 1 when a step does not do what it says (docs/e2e.md, "The walk"; every night in heavy.yml, decision 0243)
sudo env "PATH=$PATH" tools/walk.sh changed   # the same, of only the areas that what differs from origin/main reaches; `tools/walk.sh changed --list` prints them and why, and needs no root
tools/walk.sh new v0.1.12 origin/main   # what was merged between the two and gives users something: what is left to try by hand first, then what a step walks (decision 0237); needs no root
WEFT_OPENSSH_USER=root WEFT_OPENSSH_PASSWORD="$(cat password-file)" cargo nextest run -p weft-adapter-ssh --features openssh --test-threads 1 openssh   # a port's contract against its real vendor (decision 0125; .github/workflows/vendors.yml)
cargo nextest run -p weft-domain    # one crate's tests
INSTA_UPDATE=always cargo nextest run -p weft-features snapshots   # after changing what the CLI prints or the API answers: rewrite their snapshots, then read the diff (decision 0122)
cargo nextest run -p weft-features --no-capture   # the Cucumber features in specs/features, step by step
WEFT_FEATURE=replicas cargo nextest run -p weft-features --no-capture   # only the features whose file name holds it
WEFT_SCENARIO=replicas.feature:46,spreads.feature:13 cargo nextest run -p weft-features   # only the scenarios that stand there: the line of `Scenario:`, or of a row of `Examples`. However a run was started, each scenario that failed has a line at its end that begins with `scenario-failed: `
WEFT_FEATURE_PART=1/2 cargo nextest run -p weft-features   # the scenarios CI's first part of the rust leg runs (`crates/features/src/part.rs`)
tools/warm.sh              # a fresh cloud session in about a minute: the cargo-nextest CI uses, ready-made, and main's compiled dependencies as `target`, when there is none and `warm.yml` made them on main for these manifests (decision 0253); else one line says why, and the build works as before. Also as a Claude cloud environment's setup script (the documentation does not say whether the repository is there before it runs: on 2026-12-23 it was; without it only cargo-nextest is put in place)
git config core.hooksPath .githooks # once per clone: `cargo xtask pre-commit` before each commit, no push to a red main, and none of a branch without the `Changelog:` or `Walk:` line CI's plan job asks for (`cargo xtask pushed <commit>` asks it by hand)
tools/pin-actions.sh       # each action the workflows and our own actions use at its newest release's commit, as they must name it (decision 0215)
tools/second-tree.sh <ref> <folder>   # `main`, or any commit, beside a change: a worktree with a `target/` of its own that never runs what this tree built (build there before you start a program: it brings none); one that shares `CARGO_TARGET_DIR` or is given a copy of `target/` by hand does
tools/branch-rules.sh      # whether GitHub still requires of a merge to main the checks and rules this repository counts on; the night runs it too
tools/ci-wait.sh           # after every push to main: waits for its CI run; when red, says what failed and exits 1
WEFT_TOKEN=$(openssl rand -hex 32) cargo run -p weft-control-plane   # the API on 127.0.0.1:4700, data in memory
WEFT_DATABASE_URL=postgres://weft@127.0.0.1/weft WEFT_SECRET_KEY=$(openssl rand -hex 32) ...   # data in Postgres
cargo run -p weft-cli -- projects list         # the CLI against it (needs the same WEFT_TOKEN)
WEFT_CONTROL_PLANE=http://127.0.0.1:4700 WEFT_SERVER_ID=srv_dev WEFT_AGENT_TOKEN=... WEFT_DATA_DIR=/tmp/weft \
  cargo run -p weft-agent                      # an agent that claims and runs builds (WEFT_GIT_BASE=file://... for local repos)
WEFT_DATA_DIR=/tmp/weft cargo run -p weft-router   # serves the agent's builds on 127.0.0.1:8080 (send a Host header)
pnpm --dir web install && pnpm --dir web/site dev    # weft.sh, the marketing site, on localhost:4321 (web/site/README.md)
pnpm --dir web/site run live   # every page of https://weft.sh and app.weft.sh's first, as deployed: a picture of each at 1280 and 375 in web/site/live, and what is broken named (or name a local site and dashboard after it)
pnpm --dir web/dashboard build && WEFT_DASHBOARD_DIR=web/dashboard/out WEFT_TOKEN=... cargo run -p weft-control-plane   # the dashboard at 127.0.0.1:4700
node tools/readme-picture.mjs   # the README's picture of the dashboard (docs/images/dashboard-project.png) taken again, from a stack started with `WEFT_PLATFORM_DOMAIN=apps.example.com WEFT_PREVIEWS_DOMAIN=preview.example.com bash tools/factory/stack.sh up`; 2 and the picture as it was when it cannot. It is public: look at it before you push
pnpm --dir web/dashboard test   # its features in Chrome against the real control plane (after the build and `cargo build -p weft-control-plane`)
node web/dashboard/tests/again.mjs deployments.feature:49   # one scenario or more (the line of `Scenario:` or of a row of `Examples`) ten times, each on a new control plane, and in how many runs each failed: does it hold? `--runs`, `--seconds` (180), `--json <file>` instead of the report; needs what the line above does
WEFT_E2E_DATABASE_DELAY_MS=70 tools/e2e/up.sh   # the stack with its database 70 ms a trip away, as production's is: what a visitor waits for there (tools/factory/stack.sh up takes it too)
tools/e2e/server.sh start b   # another server in the stack up.sh started, with all it needs: srv_b at 127.0.0.2:8080, or `start 1` for the one with that number in the Hetzner stand-in; `stop b` (docs/e2e/stack.md)
node tools/e2e/as-server.mjs <folder> <METHOD> </path?query> [<body file>]   # one call to the agent API as the server whose key is in <folder>/key, signed as curl cannot: the status and the body (docs/e2e/stack.md)
node web/dashboard/scripts/two-teams.mjs [projects] [servers] [base] [apart] [busy]   # fills that stack, empty and open to sign-up, with two teams (15 and 5 each) whose servers call in, and with `busy` report visits and log lines, until it is stopped: what the two timings below are run on (docs/e2e/210-*)
node web/dashboard/scripts/lists-timing.mjs [base] [login] [seconds]   # against that stack: both lists every three seconds for three minutes, the once a minute checks among them, and each server of `login`'s team that did not read online
node web/dashboard/scripts/api-timing.mjs [base] [login]   # against that stack: each call a dashboard page makes when it opens, four times, lowest and highest in ms (flow-timing.mjs beside it times the pages)
pnpm --dir web/app-sdk test && pnpm --dir web/app-sdk typecheck   # @weftsh/app, the SDK an app imports (decision 0105)
pnpm --dir web run lint    # ESLint, Prettier and Unslop's TS packs on every web package; `run format` writes Prettier's layout (decisions 0128, 0129)
```

On a Mac: `cargo xtask check`, the tests of `xtask`, `tools/lib/`, `tools/factory/`, `tools/ci-wait.sh` and `tools/known.sh` work with
what it comes with (bash 3.2, Python 3.9, BSD's tools), and `.github/workflows/mac.yml` holds them to it — that job remains the
authority that those scripts run there. Linux's `cargo xtask check` also refuses `tools/**/*.py` that need newer than 3.9
(decision 1570: newer syntax, and a short list of newer library calls such as `zip(..., strict=...)`; another newer call shows
only on the Mac). Linux alone: what starts the real programs (`tools/e2e/`,
`tools/factory/stack.sh`, `tools/walk.sh`, the `tools/*-test.sh`), `tools/warm.sh`, and tests that make containers.

Tools: Rust (rustup installs the version pinned in `rust-toolchain.toml`), `cargo-nextest`, `cargo-deny`, `cargo-machete` (decision 0126), `cargo-llvm-cov` and
the toolchain's `llvm-tools` (`rustup component add llvm-tools`) for coverage (decision 0113), `cargo-mutants` for the
domain's mutation score (decision 0114), `cargo-fuzz` and the nightly toolchain `xtask/src/fuzz.rs` pins for fuzzing
(decision 0117), ast-grep at the release `.unslop/requirements.txt` pins for the Rust rule pack (`pip install -r
.unslop/requirements.txt` in a virtualenv, its `bin` on `PATH`; decision 0130), Semgrep at the release `.semgrep/requirements.txt` pins (`python3 -m venv ~/.cache/weft-semgrep &&
~/.cache/weft-semgrep/bin/pip install -r .semgrep/requirements.txt`, where the gates find it whether or not that folder's `bin` is on `PATH`, as CI does; decision 0119), docker for ZAP's image in `tools/zap-scan.sh` (decision 0120), moto's server for `tools/chaos-test.sh` and `tools/e2e/route53.sh` (`python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'`, decision 0121), QEMU (`qemu-system-x86`, or `qemu-system-arm` and `qemu-efi-aarch64` on arm64, and `qemu-utils`) and the musl target for `tools/vm-test.sh` (decision 0124), Java 11+ for TLC,
and Postgres (`initdb`, `pg_ctl`) for `weft-adapter-postgres`'s tests and the control plane's `database_trips_tests`: `cargo xtask` starts a throwaway server
for them on its own (decision 0004), and runc for `weft-adapter-runc`'s, which make real containers and so run as
root: under `sudo -n` when the gates are not root (decision 0047), with nftables (`nft`) for the test that closes an
app's port (decision 0076), pasta (`passt`) for an image app's network (decision 0077), and CRIU for its snapshot tests (Ubuntu's own package
from 26.04, CRIU's PPA on 24.04; left out where root lacks the capabilities CRIU needs, decision 0052), and gVisor's
`runsc` for its tests under gVisor (`with_runsc::`, gVisor's own repository's: Ubuntu 26.04's crashes; left out where it is missing, decision 0107), and
`sshd` (`openssh-server`) and `ip netns` for the test that a server Weft makes is locked down (decision 0108). `xtask`'s own
tests run production's Caddyfile on the Caddy weft.sh has, and fail without it: `caddy` 2.6.x on the PATH (Ubuntu 24.04's package, or
the release `.github/workflows/ci.yml` takes). `weft-features` runs a build output's function host under Node 18 or
later (every CI runner has it). The web packages (`web/site`, `web/dashboard`) need Node (pinned in `web/.node-version`),
pnpm (`corepack enable`; the version is pinned in `web/package.json`) and Google Chrome (`CHROME_PATH`). A local
`gates` run skips a gate or crate whose tool is missing and says so; CI never skips.

`tools/warm.sh` checks `main`'s compiled dependencies with no login and without GitHub's API: the bundle of a file's
attestation lies beside it in the release, as `<name>.jsonl`.
`tools/lib/sigstore-trusted-root.jsonl` holds Sigstore's public keys, which it checks that with, because a session may not
ask Sigstore's own hosts for them. It is `trusted_root.json` of PyPI's `sigstore` 4.6.0, on one
line. When Sigstore changes its keys, the script refuses `main`'s file and sessions build as before: then take it from the
newest release, and see `tools/warm.sh` say "are now in" in a checkout without `target`:

```sh
pip download --no-deps -d /tmp/sigstore sigstore
unzip -p /tmp/sigstore/sigstore-*.whl '*tuf-repo-cdn.sigstore.dev/trusted_root.json' | jq -c . > tools/lib/sigstore-trusted-root.jsonl
```
