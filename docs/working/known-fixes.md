# Known fixes

A comment in the code that says `CLAUDE.md`, "Known fixes" means this file: they stood there until 22 December 2026.

Symptom, then fix, one entry each. Never read it whole: `tools/known.sh <word>...` prints the entries that hold every word.
A new one goes at the end, under 600 characters; what takes more goes to `docs/solutions/<slug>.md`, linked from its entry.

- Optional JSON request fields that used `.and_then(Value::as_str).unwrap_or("…")` (vps-size `database`,
  nextjs-dockerfile `package_manager`) accepted `123`/`null` as the default: match `object.get(...)`
  directly (`None` / `Some(Value::String)` / `_`), held by unit tests and `json-as-unwrap-or`.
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
- A time from `date +%s%3N` lay up to 0.9 s ahead on Ubuntu 26.04 CI, now and then: rust coreutils 0.10.0 prints 7 ms as
  `700`, 63 as `630`. Take `now=$(date +%s%N)` and `${now%??????}`. To try such a fault here: `cargo install coreutils
  --version 0.10.0`, links by the tools' names, first on `PATH`.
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
  is not cancelled once it is going: the push's own run, when it comes, waits for it. If it still waits itself, the
  push's run takes its place (decision 0264). Either is fine.
- `if let Some(x) = mutex.lock().remove(..) { mutex.lock()… }` hangs: the scrutinee's guard lives to the end
  of the `if let` block. Take the value out first (`let x = mutex.lock().remove(..);`), then match on it. The Rust
  rule pack's `lock-taken-twice` finds it (decision 0130).
- The e2e stack would not start ("could not open file global/pg_filenode.map", then "Address already in use"
  on :13432): `/tmp/weft-e2e-pg` had been removed while its Postgres ran, which kept the port with no files.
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
- The install on Debian 13 stopped at "pasta  does not acknowledge TCP keep-alives" (no version between the two spaces), and
  an agent there said "pasta --version printed nothing": `--version` is lost through a pipe for the same reason. Its
  version is its package's then, from `dpkg-query` (decision 0202). A change to the install runs the VM suite before it
  merges: this one came in 30 minutes after the last run of it.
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
  [`docs/solutions/criu-and-runc.md`](../solutions/criu-and-runc.md). In this cloud sandbox it also says
  "Can't get rlimit: Operation not permitted" for any app not running as root: its root lacks `CAP_SYS_RESOURCE`,
  which nothing here can give it.
- A dashboard scenario's project read "Not in production yet" after its Given built two deployments, but only in the
  whole run: every scenario's apps go to the one test server, `srv_browser`, 512 MB a production, and the run had
  filled it, so new productions waited for room. Each scenario has a control plane of its own now
  (`web/dashboard/tests/anew.mjs`), so only its own apps count against `MEMORY_MB` in `tests/steps/fixtures.ts`.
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
  Ports come from below the ephemeral range, as the agent picks an app's: a test that listens itself takes
  `weft_testkit::listener` (`listeners` for several addresses), held from its pick on. `free_port` is for a port another
  program binds, and such a test tries another when it was taken. An address where nothing answers is
  `weft_testkit::closed_port`, held while it is kept. `cargo xtask check` refuses a `bind` on a `free_port()`, and a
  `bind` whose `local_addr()` is read in the same expression.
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
  any it needs) and `rm -rf target/debug/incremental`, then remove `/tmp/weft-xtask-postgres-*` (before
  #1674 `/tmp/weft-postgres-*`) no Postgres runs in.
- A preview's smoke test said "no screenshot: Chrome took longer than 60 s" on every machine: chromedp builds its headless
  shell without `--screenshot`, `--dump-dom` and `--print-to-pdf` (`headless_enable_commands = false`), and such a Chrome
  takes the flag without a word and waits to be asked over DevTools. The agent asks it (`bins/agent/src/screenshot.sh`,
  decision 0084). To see whether a Chrome has them: `grep -c dump-dom <the program>`.
- A script that read Chrome's DevTools pipe hung once in 60 runs, each time on the last answer: `grep -z -m 1` on the
  pipe never said what it had read. Bash's `read -r -d ""` did, 900 times of 900. One run that works proves little of a
  script that talks with Chrome: run it some hundred times, four at once, each with a `--user-data-dir` of its own.
- Chrome over DevTools gave no picture of some pages, without an error: `Page.captureScreenshot` is never answered (or
  `Not attached to an active page`) when the page goes on to another meanwhile, and with `Page.enable` on, a page that
  opens an `alert` waits for `Page.handleJavaScriptDialog`. Ask again after the next `Page.loadEventFired`, and answer
  `Page.javascriptDialogOpening` (`bins/agent/src/screenshot.sh`).
- Bash's `read -t` took a big message apart: on a timeout, what it had read is in the variable and gone from the pipe, so
  keep it and add the next read to it. And `$?` after `if ! read` is always 0: use `read ... || code=$?`.
- The features test aborted with "has overflowed its stack" after a change that grew nothing near it: the step that checks
  every operation has a `weft` command built clap's whole command tree (`Cli::command()`, deep in a debug build) on the
  test thread, which also polls every scenario, and it had been a hair under that thread's 2 MiB. A step that builds the
  CLI does it in `spawn_blocking`, as `weft()` does. To find such a step: the run passes with `RUST_MIN_STACK=8388608`
  if it is depth, not recursion; then run each feature alone (`WEFT_FEATURE=<name>.feature`) to find the one that aborts.
  When every feature aborts before its first step ends, it is the scenario's world: cucumber's futures hold `Weft` by
  value, and a debug build copies it dozens of times a frame (at 6 KB it took the whole 2 MiB, 360 KB in one frame). A
  field holding more than a few hundred bytes inline is boxed (`config`, `control_plane`, `mcp`, `routing_table`).
  `gdb -batch -ex run -ex bt` on the binary `cargo nextest list -p weft-features --message-format json` names shows the frame.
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
  app's user (decision 0077). The test stack opens it by itself and says so (`tools/e2e/up.sh`, `stack.sh up`,
  `server.sh` for containers), and so does nextest before this crate's tests (`tools/lib/open-tun.sh`). Only a test
  binary started without nextest still needs `sudo chmod 0666 /dev/net/tun`; `uptime` says whether the machine restarted.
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
  its autoscaler off. That is a second call, and a pass fell between the two: the test server now calls in before an
  account is connected and the account goes with its scenario (`noClouds` in `tests/steps/fixtures.ts`), so no pass
  finds a server to add. A pass may still finish a server the scenario is removing, which is retired first and destroyed
  after: a step that removes one says so first (`removes` in `tests/scenario-clouds.ts`). To find these here, delay every `_next/static/chunks/` request after the first three by 1.5 s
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
  first). runc checkpoints with `CRIU_PMC_OFF=1`: see [`docs/solutions/criu-and-runc.md`](../solutions/criu-and-runc.md),
  9. A CRIU assertion that only some runs hit points at an app's memory layout: read CRIU's source at the line it names
  (Ubuntu's `.orig.tar.xz`, unpacked and read, never built).
- A server read offline for good while its agent ran: the session's disk had filled, `eprintln!` panicked in the agent's
  loops that print (jobs, crons, house-keeping) and each ended alone, while two that print nothing while idle kept the
  process up, so systemd (`Restart=always`) never started it again. A loop meant to last as long as its process ends the
  process when it ends (`together` in `bins/agent/src/held.rs`; the control plane's tasks, `Loops` in
  `bins/control-plane/src/loops.rs`; the router's, `Duties` in `bins/router/src/duties.rs`; none
  prints with `eprintln!`, and a `tracing` line the output refuses is dropped). `gdb -batch -p <pid> -ex 'thread apply all bt 3'` shows which loops a process has
  left; to try a full disk, give a program its output on a 64 KB tmpfs (`mount -t tmpfs -o size=64k`), padded to a whole
  page (tmpfs fills a page it has already handed out, and pads the log again once start-up has written to it), then fill
  the rest.
- The Release rehearsal's dashboard job failed at once with `ERR_PNPM_BAD_PM_VERSION` ("configured to use 10.28.0 of pnpm.
  Your current pnpm is v12.28.0"): corepack takes the pnpm the nearest `package.json` with a `packageManager` names, and
  `pnpm --dir web ...` run from the repo's root, which has no `package.json`, got corepack's own default. Run pnpm from
  `web/` or below (`working-directory: web`), as CI and `heavy.yml` do. `corepack pnpm --version` from each folder shows it.
  It ended with #363: the root has a `package.json` that names the same version and nothing else, so `pnpm --dir web ...`
  runs from the root too, and `cargo xtask check` holds the two to each other. Workflows still run pnpm from `web/`:
  `--dir site` finds nothing from the root.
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
- `Text file busy` (ETXTBSY, `ExecutableFileBusy`, os error 26) as a test runs a stand-in program: the kernel runs no
  file that somebody has open to write, and writes to none that runs. Either the test copied it onto a program that
  still runs, or a program another test (or thread) was just starting held it open, from its fork to its exec; then a
  new path or a rename does not help. Have a child write it and put it in place whole: `weft_testkit::write_program`, or
  `weft_testkit::copy_program` for a copy. `cargo xtask check` refuses most other ways (`program-written-by-its-own-test`).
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
  December 2026): #105 brought the check that lists what reads a request's body, and #115 had set four such limits
  since #105's CI ran. Seconds of `cargo xtask check` on the two together find it, and `tools/factory/merge.py`
  runs them before it merges when `main` has moved since CI (`docs/working/factory.md`, "What holds it").
- `openat2` with `RESOLVE_IN_ROOT` or `RESOLVE_BENEATH` failed once in a coverage run with "Resource temporarily
  unavailable" on a link that climbs with `..`: the kernel answers `EAGAIN` when anything on the whole machine is renamed or
  mounted while it follows one, and means it: ask again (`crates/folders/src/rooted.rs`, whose test renames beside it).
- `https.feature`'s "answers over HTTPS" then failed on CI with the same words after no bytes at all (run 51062250512):
  cucumber polls every scenario on one thread, and the step's own TLS client ran on it, so another scenario's step that
  kept that thread busy held up its handshake past the ten seconds the router gives one. A client a features step runs
  is spawned (`tokio::spawn`), away from that thread (`ask` in `crates/features/src/steps/https.rs`).
- `moves.feature` over HTTPS then failed with those words too (run 52290564759, #1793), its visitors spawned: the runner was
  slow for all of it (170 s, where 100 s is usual), and a handshake took over the router's ten seconds. A process stopped for
  11 s (`kill -STOP`) gives the same words. A scenario's router now waits two minutes for each step of a connection
  (`with_waits` in `router_beside`): a limit by the machine's own clock that no scenario is about is made longer there.
- A scenario's second server could not start: "srv_2's router cannot listen at 127.0.0.2: Address already in use" (`main`,
  run 51100211406). The pool's port was free at the first address and taken at the second. A pool holds its port at every
  address from its first server on (`Places` in `crates/features/src/steps/places.rs`). Its HTTPS port was still picked
  and let go of ("HTTPS at 127.0.0.1:21284: Address already in use", run 51365461412): it is held the same way now, and a
  router is given a listener for it, never an address to bind later.
- A scenario's step that stands in for a timer waited out the servers' held claims (20 s) and met its time limit on GitHub's
  runner: it changed what they wait for and told nobody. Such a step announces what it did, as the timer does
  (`state.changes.announce`). Told at once, `moves.feature` then failed every time, on a fault the wait had hidden.
- `main` went red on a step with a ten-second limit ("the server runs no process of prj_1", run 51108941929) that nothing
  near it had changed: the scenarios' run had grown to 200 s on the runner and 7.8 GB, and starting a process costs what
  its parent holds. Every copy of the control plane's `AppState` copied all it held; it is one pointer now. The run fails
  if it ends holding 2 GB. To see what fills such a process, count the text in its heap (`/proc/<pid>/maps`, then `mem`).
- Commits from a second clone or a worktree of it went in unformatted and CI's lint found it: the commit hook is turned on
  once per clone, not by the repository. `git config --get core.hooksPath` says `.githooks` where it runs.
- A dashboard scenario failed once in a full run at its first step, "hetzner refused the token: unable to authenticate", and
  passed alone: its token was random hex, the stand-in refused any that starts with `bad`, and one in 4,096 does. The
  stand-ins refuse `bad-`, which hex never holds. A word that means "refuse me" is one a made-up value cannot spell.
- A build's wall failed for an agent that is not root, on servers and CI's runner and not here: `mount -o remount,bind,ro`
  in a user namespace is "Operation not permitted" where it would drop a `nosuid`, `nodev` or `noexec` the server's mount
  has, and binding `/proc/sys` alone is "wrong fs type" where binfmt_misc is mounted in it. Name the options a mount has
  beside `ro`, and bind with what is mounted inside (`crates/adapters/buildah/src/wall.sh`). To see it here: `unshare -m`,
  remount `/sys` and `/proc` with those options, mount binfmt_misc, then run the tests as an ordinary user.
- Three of `weft-adapter-buildah`'s tests passed here (24.04, buildah 1.33) and failed on CI (26.04, 1.42), which keeps
  a step's cache mounts to folders of its own and refuses a bind mount out of the build's. To run them with 26.04's here:
  unpack its `buildah`, `libgpgme45`, `libsubid5`, `libassuan9`, `libc6` and `netavark` from `archive.ubuntu.com` into one
  folder, sums checked, and in `unshare -m` mount an overlay of its `usr` over `/usr`. Install none of them.
- A command ends half way with exit code 143 or 144 and no message, or `up.sh` or `down.sh` "kills the shell": a `pkill -f`
  in it matched the shell itself, whose command line (`bash -c "<all of it>"`) holds the pattern. Use `pkill -x <name>` (15
  characters at most), or a pattern that starts with `^`; `cargo xtask check` refuses the rest in scripts, workflows and
  `docs/e2e.md`. `tools/lib/e2e-stop.sh` stops the test stack.
- An app just put into service answered 502 once on CI ("Connection refused"), and answered a second later: the agent's
  check that a port was free listened on it for a moment, and a program another thread was starting held a copy of that
  socket until it ran. The agent, asking whether the app it had started listened, was answered there, found nothing
  listening when it read whose socket it was, and took that for "cannot tell", which counts as serving. The check
  now binds and never listens, and a port nothing listens on is asked again (`specs/tla/AppPorts.tla`). Found by 32 agents
  in one process starting apps beside 12 threads starting programs and 12 busy loops: once in 1,653 starts. A scenario's
  502 now says where the router sent it, what still runs of the app, and what it printed (`steps/asking.rs`).
- `d2glxqk2uabbnd.cloudfront.net ... Forbidden`, or `toomanyrequests` from Docker Hub, when a base image is pulled in a
  cloud session: `public.ecr.aws` sends its layers from a host this network refuses. Use Google's mirror of Hub,
  `mirror.gcr.io/library/<image>`, for example `mirror.gcr.io/library/alpine:3.20`.
- `the 'cargo' binary ... is not applicable to the '1.100.1-...' toolchain`, or `could not rename downloaded file from
  ....partial`: two first cargo calls of a fresh session installed the pinned toolchain at once, and rustup does not lock.
  Run one cargo call alone first (`cargo --version` in the repository). If it is broken already:
  `rustup toolchain uninstall 1.100.1-x86_64-unknown-linux-gnu`, then that call again.
- `docker: dockerd: No such file` after `apt-get install runc`: Ubuntu's `runc` takes `docker-ce` and `containerd.io`
  away. Leave it out: `containerd.io` brings `/usr/bin/runc`. If it is done already:
  `apt-get install -y docker-ce docker-ce-cli containerd.io`, then `setsid /usr/bin/dockerd`.
- Walking an upgrade, every app restarts once and visitors get 502: the older release could not run containers on this
  machine and ran plain processes, the newer one can, so each app changes its runtime. Set `WEFT_RUNTIME=processes` on the
  agent of both.
- TLA+ copied from an issue does not parse at `EXCEPT [p]`: a session's write to GitHub drops an exclamation mark that
  stands right before `[`. Put it back: `EXCEPT ![p]`. In an issue, write it with a space, `EXCEPT ! [p]`, which TLC takes
  too, or keep the model in a file of a branch.
- `fatal: git fetch-pack: expected shallow list`, or `expected shallow/unshallow, got NAK`, from a git host made by hand for
  a test: each answer to a `--depth` clone starts with the shallow list, and an empty one is its end alone, `0000`. The
  request without `done` gets only that; the one with it gets `0000`, then `0008NAK`. Do not advertise `no-done`.
- `'TargetConditionals.h' file not found`, or `unrecognized command-line option '-arch'`, from `ring` in a `cargo check
  --target aarch64-apple-darwin` on Linux: no Apple SDK. In a folder D put `TargetConditionals.h` (empty), `assert.h`
  (`#define assert(x) ((void)0)`) and `string.h` (`stddef.h`, then `memcpy`, `memmove`, `memset`, `memcmp` declared). Set
  `CC_aarch64_apple_darwin=clang` and `CFLAGS_aarch64_apple_darwin="--target=arm64-apple-darwin -ffreestanding -nostdlibinc
  -isystem $(clang -print-resource-dir)/include -isystem D"`. To check only, not to link.
- `invalid peer certificate: UnknownIssuer` from the CLI or the agent behind a local Caddy with `local_certs`, or a
  proxy that shows its own certificate: neither reads the system's store. Both go by `SSL_CERT_FILE` in their own
  environment too (a PEM file with that authority; decisions 2001 and 2231), and where that does not hold the certificate
  either, the error says why each refused and names the file. The agent's calls to the team's bucket (`could not reach the
  team's bucket: io: invalid peer certificate: UnknownIssuer`) and all of the CLI's do so since 30 December 2026. An older
  one trusts Mozilla's roots alone: give the test's Caddyfile one more block, `http://127.0.0.1:<port>`, with the same
  lines as the site being tried, and point the CLI there with `WEFT_API_URL` and the agent with `WEFT_CONTROL_PLANE`. The
  CLI does not read the second: it would go to its default, `http://127.0.0.1:4700`, past Caddy, and seem to work.
- `net::ERR_CONNECTION_REFUSED` or "Connection refused" straight after `setsid bash tools/e2e/up.sh`: where `setsid`
  leads its process group, as the first command of a tool call may, it goes on in a child and returns at once, before
  the stack is up. `setsid -w bash tools/e2e/up.sh < /dev/null` waits for it, and ends with its exit code.
- `Deleting certificates/local/<name> because key is empty`, then `Obtain: saving assets: … no such file or directory`
  and `"retrying_in":60` in Caddy's log, or `no app.weft.sh` from `deploy_scripts::caddy_tests` (#677): on every start
  Caddy 2.6 cleans its storage while it makes its certificates, and deletes the folder of one whose key is not saved yet.
  Do not wait longer: give each site of the test `tls { on_demand }`, and ask only once the log says `finished cleaning
  storage units`, as `Front::start` does.
- `never happened: it serves` in the agent's tests of its hosts, with nothing logged: another program held the port when the
  server host looked, which took it for the app's own server and ended with status 0. It now looks again for a second,
  and then says `EADDRINUSE` (`hosts_port_tests.rs`, issue 733).
- A dashboard scenario that takes 4 s alone and 20 to 30 on CI: look for `clock.runFor` over minutes. It waits after each
  timer it fires, and every server not installed that earlier scenarios left is a timer a second. `minutesPass`
  (`web/dashboard/tests/page-clock.ts`) passes them, and ESLint refuses the other. To see which steps take the time, give
  Playwright a reporter that prints each `onStepEnd`'s duration, and run the same shard (issue 733).
- A dashboard scenario ran out of its time at `await (await page.waitForResponse(...)).finished()`, Chrome idle and answering
  (#740): the page open before `goto` was still reading the same address, its answer was the one picked up, and an answer whose
  page is left between its headers and its end never ends. Go to `about:blank` first, then wait for the response, then `goto`.
- A test's Chrome (158 and later) is gone, "Target page, context or browser has been closed", and its log says `Check failed:
  has_site_`: the page holds a sandboxed iframe and was set with `setContent`, so it is `about:blank`, of no site. Serve it
  at an address, with `page.route` and `goto`, and give it an empty icon (`<link rel="icon" href="data:," />`), as `open`
  does in `web/dashboard/tests/steps/mcp-pages.ts`. The headless shell shows it only with `--site-per-process`.
- The Postgres adapter's tests time out or fail in numbers, and gigabytes of disk are gone: they never drop their databases,
  so each run against a server you keep (`WEFT_TEST_DATABASE_URL`) leaves some 640 of 10 MB, `weft_test_<random hex>`. With
  no run going: `echo "select format('drop database %I', datname) from pg_database where datname like 'weft\_test\_%' \gexec"
  | psql "$WEFT_TEST_DATABASE_URL"`. With that variable unset, `cargo xtask` starts a Postgres and deletes it after the run.
- A pull request closed by itself as merged, though nobody merged it (#201): it was to go into another branch, not `main`,
  and that branch took in its commits, which GitHub counts as a merge. It cannot be reopened: open a new one to `main` from
  the same branch (#254), and look whether `main` has the change before you call it done.
- A release program was a third larger than it should be and `file` said "not stripped", with `strip = "symbols"` in
  `[profile.release]`: Cargo 1.100.1 forgets the profile's `strip` for a package with settings of its own
  (`profile.release.package.<crate>.codegen-units`), without a warning, and setting it on the profile again does not help.
  Set `profile.release.package.<crate>.strip` too; `cargo build --unit-graph` shows what each crate really gets.
- `ls: cannot access 'target/debug/deps': No such file or directory`, or no `target/debug/deps/weft_agent-*`, when you look
  for a built test program to run in a loop: cargo 1.100 puts it at `target/debug/build/<crate>/<hash>/out/<crate>-<hash>`.
  `cargo test --no-run -p <crate>` prints its path, and `cargo nextest list -p <crate> --list-type binaries-only
  --message-format json` has it as `binary-path`.
- `could not read the root certificates in /root/.ccr/ca-bundle.crt: Permission denied` from an agent that was installed: it
  runs as `weft`, and `/root` is closed to it. Copy the bundle to `/etc/weft-ca.crt` with mode 644, and name that as
  `SSL_CERT_FILE` in `/etc/weft/agent.env`.
- A test passes beside endless loops here, and others see it fail on a busy machine: Linux shares the processors out by
  session (`/proc/sys/kernel/sched_autogroup_enabled`), so all loops of one shell count as one. Start each with
  `setsid -f timeout 420 sh -c 'while :; do :; done'`: beside six loops of one session a seventh process had a whole
  processor of four, beside six with a session each 57%. The `timeout` ends them: they are no jobs of the shell, so
  `kill $(jobs -p)` leaves them running.
- A router started by hand says `the agent did not answer a hello` with `No such file or directory`, and asks for no
  certificate: it asks for none until an agent has answered (`bins/router/src/issuing.rs`). Start the agent beside it, or a
  Unix socket at `<data>/agent.sock` that answers each line with `{"answer":"hello","frozen":[]}`.
- Two routers by hand at `127.0.0.2` and `127.0.0.3` look like one server, and a certificate is ordered that should be refused:
  a call between them comes from 127.0.0.1 whichever is asked. Give each a network namespace and an address of its own, joined
  by a bridge.
- A stand-in for `pasta` on the agent's `PATH` is never run, or `another program took each of the 3 ports picked for it` after
  one: pasta is started with a `PATH` of its own (`crates/adapters/runc/src/network.rs`), and only what the system calls `pasta`
  or `pasta.avx2` is ended. A stand-in that runs `/usr/bin/passt` is called `passt.avx2`, lives on and holds the port. Move the
  real one to a folder of its own under the name `pasta`, have the stand-in at `/usr/bin/pasta` `exec` that, and put it back.
- `mapfile: command not found` on a Mac alone: its bash is 3.2. To have one here, where `ftp.gnu.org` answers 403, take
  `https://old-releases.ubuntu.com/ubuntu/pool/main/b/bash/bash_3.2.orig.tar.gz` (a tarball in a tarball), then
  `./configure CFLAGS="-O1 -std=gnu89 -w" && make -j1`: two to four minutes.
- `Could not open /proc/self/uid_map: Permission denied` from pasta when you try snapshots in the sandbox with the app as root
  (`docs/solutions/criu-and-runc.md`, 4): pasta started as root turns itself into `nobody`, and has no network here either way.
  QA (#711) went on by having `network::connect` return early, with the port file written and its own process as the holder, and
  leaving out `isolation::join`: the app is then on the server's network. Never commit that.
- `method not found: resources/read` from `/v1/mcp`: only MCP's newest revision has resources. Send the headers
  `mcp-protocol-version: 2026-07-28`, `mcp-method: resources/read` and `mcp-name: <uri>`, and in `params._meta`
  `"io.modelcontextprotocol/protocolVersion": "2026-07-28"` and `"io.modelcontextprotocol/clientCapabilities": {}`. The free
  tools' pages (`ui://weft/domain-check.html`) are on `/v1/mcp/keyless`.
- A `<style>` that a Playwright init script adds changes nothing on the dashboard: the page's content security policy drops it.
  `const s = new CSSStyleSheet(); s.replaceSync("..."); document.adoptedStyleSheets = [s];` is let through.
- Chromium with `--host-resolver-rules` shows the live site, or `ERR_TUNNEL_CONNECTION_FAILED`: it goes through `HTTPS_PROXY`,
  which does not know the rule. Start it with `HTTPS_PROXY`, `https_proxy`, `HTTP_PROXY` and `http_proxy` unset, and look at
  `response.serverAddr()`.
- The "before" pictures show the pull request's dashboard, though main's build was copied to `web/dashboard/out`: `stack.sh up`
  builds the dashboard at every start. Copy it in after `up`; no restart is needed.
- `could not open '.git/worktrees/<name>/FETCH_HEAD'` from `git merge FETCH_HEAD`: it belongs to the worktree that fetched.
  Merge the commit's id (`git rev-parse FETCH_HEAD` where you fetched), or fetch again in this one.
- A router of the test stack never says `waiting for DNS`, and has a certificate for a name nobody made: with `WEFT_ACME_ROOT`
  (`WEFT_E2E_ACME=1` sets it) it asks for any name and looks none up. To see the look, start it with
  `SSL_CERT_FILE=<stack>/ca/ca.pem` in its place, for a name that is not under `.localhost` or `.test`: for those it never asks.
  A line in `/etc/hosts` is an answer of DNS to it.
- A spread that was put in the database by hand is gone, and `weft activity` says `stopped spreading <app>'s production to
  <server>`: the autoscaler ends one whose servers all used 30% of their processors or less for three minutes, also for a team
  with no cloud. Start the agents with `WEFT_CPUS=1`, and have the app keep one thread busy on its home.
- `the endpoint is not at a public address` when a bucket at moto or `tools/e2e/s3.mjs` is connected on the test stack: `up.sh`
  refuses private addresses for buckets, as production does. Start it with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1 tools/e2e/up.sh`.
- `no picture of <address> at <width>: page.screenshot: Timeout 20000ms exceeded` in the walk's `website` area, on GitHub's
  runner alone (#957): Chrome is not stuck. A picture of `/docs/self-hosting` or `/docs/guide`, tens of thousands of pixels
  tall, is 3 s of one processor, which it did not get among the 27 areas of the first wave. The area is in the second since.
  What was seen, and how to see it elsewhere: [`docs/solutions/walk-tall-pictures.md`](../solutions/walk-tall-pictures.md).
- `tools/lib/e2e-up_test.py` failed on CI, "OSError: [Errno 98] Address already in use" (#1091), for two causes. Copies that
  ran at once picked the same port and used it later: a copy now keeps a mark bound for each block of ports it takes, and
  another passes that block over. And a program that a thread starts has every socket of the process until it execs, also
  one another thread lets go of meanwhile: the ports are now picked before the tests run (`specs/tla/TestPorts.tla`).
- `Production going down is mailed` failed on CI with `was mailed []`, though the scenario had killed the app and checked
  production three times (#1093): a killed app's port is anyone's, another scenario's app started on it within the second
  before the checks, and the router, which sends there until the agent's next turn, had that one answer 200. Seen in 7 of
  228 runs with 15 ports to choose from and a second before the checks. A step that kills an app keeps its port dead
  (`weft_testkit::port_of_the_killed`, by `kill_all_of` in `crates/features/src/steps/uptime.rs`). An app that ends as its
  port was taken by one that does not answer now goes on another port too, where its deploy had failed.
- An app in a container never came back on a second server of one machine (cgroup v1): "unable to destroy container: Failed
  to remove paths: .../unified/weft/..., .../systemd/weft/...". runc cannot delete a container while another's processes are
  in a cgroup it had, in any hierarchy. Give each server its own in all of them, `systemd` and `unified` too, and delete in
  the mount view it was made in (`WEFT_E2E_VIEW`). `ownHierarchies` in `tools/walk/team.mjs` still leaves those two out.
- `cannot fetch https://github.com/.../SHA256SUMS: io: invalid peer certificate: UnknownIssuer`, a halted rollout, in a cloud
  session: a released agent from before 29 December 2026, which trusts the roots built into it and not the session's proxy.
  Later ones trust those in `SSL_CERT_FILE` too. For an older one, get the release's `SHA256SUMS`, `SHA256SUMS.sig` and
  `weft-<version>-x86_64-unknown-linux-musl.tar.gz` (`curl -fLO`, which knows the proxy) into `<folder>/v<version>/`, and start
  the control plane with `WEFT_RELEASES_URL=file://<folder>`. The signature is checked as before.
- `an install key works only on a call signed with the key pair the agent makes`, a 401 when the agent API is called by hand
  with a server's key: each call is signed (decision 0181), which curl cannot. `node tools/e2e/as-server.mjs <folder> GET
  /v1/agent/routes` signs and sends one, with the server's key in `<folder>/key` (`docs/e2e/stack.md` says how to get it).
  The operator's token (`$WEFT_E2E/agent-token`) gets in unsigned, but does not try who may call.
- `403 Forbidden ... GitHub GraphQL is not available` from `gh release download`: it asks GraphQL, which a session's proxy
  refuses. `gh api repos/Weftsh/weft/releases/tags/<tag> --jq '.assets[]|[.id,.name]|@tsv'` gives the ids, then `gh api -H
  'Accept: application/octet-stream' repos/Weftsh/weft/releases/assets/<id> > <file>` gets one.
- Lines written by hand into a server's `callers.json` vanish mid-run: an agent whose runtime takes calls keeps the ports it
  gave in memory, and writes the whole file from there when an app arrives. Write them before that agent starts: it reads the
  file once, then, and keeps a line while its revision runs or is routed there. Or call from an app whose port it gave.
- A second `weft servers drain`, back the other way, moves nothing ("forwards its requests until its names point at"): an app
  takes no other move until its last one has ended, ten minutes after its names and visitors were led to the new server
  (`FORWARD_WINDOW`). Wait for that, or start afresh: `tools/factory/stack.sh down`, then `up`.
- `lint` was cancelled at its 15 minutes in "TLA+ specs", with an orphan `java` (#1377): a change to `tools/check-specs.sh`
  checked every model there, 16 minutes by then. They have a leg of their own now, with a runner more for each 150
  configs. One run of TLC 1.7.4 stood still for ever beside it (a lost wake-up, `StateQueue.suspendAll` in `jstack`): the
  script ends one that uses no processor time for a minute, and starts it again once.
- A Postgres started by hand dies in the middle of a run (`PANIC: could not open file ".../global/pg_control":
  Permission denied`), and later tests time out in numbers: its data was under `/tmp/claude-0`, which is root's alone
  (0700) and goes back to that after a `chmod`. Give it a folder of its own in `/var/tmp`, with `chown postgres`.
- `1 bucket secret is sealed under no key this control plane holds, so it does not start`, after a row of
  `storage_connections` was copied to another team in SQL: a bucket's secret is sealed for its own team, so the copy
  does not open. Delete the copy. Sign each team in (`WEFT_OPEN_SIGN_UP=1`, then `node tools/e2e/login.mjs <login>`)
  and connect its bucket with `$W storage connect`.
- ``send `Authorization: Bearer <token>` with a valid token``, for a row put in `api_tokens` by hand: its login has no
  row in `members` for that team, or `created_at` is in seconds. It is in milliseconds, and with no
  `personal_expires_at` a token lasts 90 days from it. Better, make no row: start the stack with `WEFT_OPEN_SIGN_UP=1`,
  then `node tools/e2e/login.mjs <login>` makes a second team, with no browser (`docs/e2e/stack.md`).
- `violates check constraint "revisions_status_check"`, when a deployment's row is to be made unreadable by hand:
  `status` takes its own words only. `UPDATE revisions SET promoted_from = 'no id' WHERE id = '...'` does it: `left out
  of a list: this release cannot read these rows` in the control plane's log. The space matters: `damaged` is a right
  id, and the row still reads.
- A move put in `moves` by hand keeps an empty `led_at` for up to 150 s on a control plane just started, and nothing is
  wrong. In its first 60 s no server's silence and no passed day lead a move (`led_by` in
  `bins/control-plane/src/moving.rs`); then the old server's word has to be 60 s newer than the move's last step
  (`WORD_SETTLES`); and it looks every 30 s. Wait three minutes before you call it a fault.
- `srv_b failed: ... 127.0.0.2 is a private or local address`, where a move should end with `srv_b stopped calling in`:
  the failover asks a quiet server's router on port 80 after 30 s, and is refused on the loopback, before the move's own
  look at 60 s. Start the stack with `WEFT_E2E_UPTIME_VIA=http://127.0.0.2:8080`, which has that address trusted, let
  something answer there (`python3 -m http.server 80 --bind 127.0.0.2`, in an empty folder), and stop srv_b's agent
  alone.
- `Only an admin of acme can connect its installation of the App`, for a second team on the test stack: `up.sh` makes
  octocat alone an admin of acme (`WEFT_E2E_ADMINS`). Install the App on that login's own account. After
  `source tools/e2e/env.sh`: `mkdir -p $E/git/mona && cp -r $E/git/acme/shop.git $E/git/mona/`, then, signed in as mona,
  open `http://127.0.0.1:4701/apps/weft-e2e/installations/create?account=mona&repositories=shop`. `weft github repos` with
  mona's token lists `mona/shop`.
- An app crashed by hand answers seconds later the first time, and the next time a visitor waits, or reads "This app is
  starting: try again in a moment.": the agent starts an app that crashes again within a minute of its start only after
  10 s, then 20 s, doubling up to 5 minutes (`restart_delay`). It counts in its own memory, so
  `tools/factory/stack.sh up --keep-data` before each try starts from none; an app left up for a minute is forgiven too.
- `weft servers label srv_a prod,build`, and a preview still goes live, where it should say
  `waiting for a server: no server has the label`: a label says where new apps go. All previews of a project are one app,
  and once they have a place on a server they stay there. To make one wait, deploy a preview of a project that never had
  any, or stop the stack's agent.
- `Your first app is live. Add a card to keep deploying`, when a test needs two live deployments and a team with no card:
  one that is ready is all a team gets without the plan, and a preview counts. Make them with billing off
  (`tools/factory/stack.sh up`), then `WEFT_E2E_STRIPE=1 bash tools/factory/stack.sh up --keep-data` turns it on over the
  same data. Without the `down` or `--keep-data`, `up` leaves a running stack as it is and bills nobody.
- A test of xtask hangs on a Mac alone, `mac` red after 600 s: `one_failed_file_is_red_whatever_the_others_did_and_one_not_tried_is_not`
  with `fine_test.sh: 1 file ran, 1 times each; stopped at 600.2 seconds`, though `fine` is only `true`. A Mac cannot make a
  pipe that is closed on exec from the start, so a program forked by another thread in that moment keeps it, and the first
  one's `spawn` waits until that one ends. Start programs from several threads with `tools_lib::start`, one at a time.
- For a real systemd in the cloud sandbox (`systemctl is-system-running` says "offline", `systemd --test`
  ends silently): in `unshare --mount --pid --net --cgroup --uts --ipc --fork --mount-proc`, mount a tmpfs on `/run` and
  cgroup2 on `/sys/fs/cgroup`, then `SYSTEMD_UNIT_PATH=<your folder> exec /usr/lib/systemd/systemd --system --unit=<an
  empty .target there>`; `nsenter -t <its pid> -m -p -n -C systemctl start <unit>`. Give each unit
  `DefaultDependencies=no` ("Unit sysinit.target not found"). Never add the system's own unit folder: its
  `systemd-tmpfiles` empties the real `/tmp`.
- ssh hangs and sends no password when its `SSH_ASKPASS` script leaves something in the background (`sleep 1; kill
  $PPID`, to cut ssh off): ssh reads the answer until its pipe is closed, and the background process holds that pipe on
  a second descriptor too, so `>/dev/null 2>&1` is not enough. Write the script in Python: `subprocess.Popen([..],
  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, close_fds=True)`, then print the password.
- A program started by `unshare --fork --kill-child`, with `--pid` or without, goes on after `unshare` is killed
  (`postgres:16-alpine` run by hand): Linux forgets the signal that `--kill-child` asks for when the program changes its
  user, as an image's entrypoint does. Kill the program itself, by its id.
- A reader of sshd's lines finds nothing in what `sshd -E <file>` wrote (`maximum authentication attempts exceeded`):
  sshd writes `error: ` in front only for syslog, not for a file or stderr. Run it without `-E`, and read a datagram
  socket of your own at `/dev/log`.
- `timeout 5 setsid -w ssh ..` ends, and `ssh` goes on and sends an empty password later (Ubuntu 25.10): where `setsid`
  leads its process group it runs the program in a child, and `timeout` ends `setsid` alone. Write `setsid -w timeout 5
  ssh ..`.
- `Error: refusing to fall back to plain processes ... cannot tell which containers there are already`, in a trial whose
  `runc` in front of the real one makes `list` fail: the agent asks up to five times within a second as it starts, and
  ends when none is answered, as it should (decision 0207). Let the first `list` through and fail the later ones (count
  them in a file); the second is the builds' own, whose failure is only a warning.
- `Memory cgroup out of memory: Killed process (ip)` while a loop changes a server's neighbours (`ip neigh`): one
  long-lived `ip -batch -` that a loop feeds never gives its memory back, some 700 MB a second. Write the lines to a file
  and loop `ip -batch <file>; sleep 0.05`.
- A Playwright script that puts `main`'s dashboard in the place of the branch's with `page.route` shows the branch's own
  page after signing in: a page reached by a redirect is not intercepted, only the address that was asked for first.
  `page.goto` the page again once signed in, and look for something only `main` has before the picture is taken.
