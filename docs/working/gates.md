# Quality gates and the CI budget

## Quality gates

| Gate | Pre-commit hook | CI (pull request and `main`) |
| --- | --- | --- |
| rustfmt's layout, on every Rust file but Semgrep's fixtures, those `cargo fmt` does not reach too (`xtask/src/layout.rs`, in `cargo xtask check`) | Yes | Yes |
| Architecture (dependencies, the pnpm workspace's packages and imports, and no I/O calls in pure layers), file sizes, a Rust file that no `mod` names (`xtask/src/unnamed_files.rs`), one that ships under a test's name, which the rule pack's `ignores` pass over: `*tests.rs`, or a file or a folder whose name starts with `tests` or `stand_in`; a rule that leaves files out by another name is refused (`xtask/src/shipped_test_names.rs`), a check that reads Rust and whose tests do not ask it the hard cases, or one that reads a call or an object of a script and whose tests do not ask it the layouts (`xtask/src/hard_cases.rs`), a test of xtask that gets at the repository around `own_tree.rs`, or compiles in a file whose change does not start it (`xtask/src/own_tree_ways.rs`), a test of xtask that starts `bash`, `sh`, `node` or `git`, or one of a crate or a program that starts `bash`, in its caller's language, and one of either, or what a crate or a program ships, that starts `git` with the variables by which its caller names a repository (`xtask/src/test_programs.rs`), a step of a scenario that begins `within N seconds`, or one of the dashboard's that expects "just now" or "5 seconds ago", which are over before a slow machine has drawn them (`xtask/src/timed_steps.rs`), a step that waits up to a limit written as a number (`xtask/src/timed_waits.rs`), a test that names its own folder under the system's temporary one (`xtask/src/temp_folders.rs`), crate map, secret scan, a kind of key Weft mints that the secret scan does not know (`xtask/src/secret_shapes.rs`), a file outside `web/` that `web/site` names or gets an answer from and whose change does not run its gate, or a call or a path out of `web/` there that does not say whole what it asks for (`xtask/src/affected_web_reads.rs`), migration lint, Astro scoped CSS vs static template, what weft.sh and its tools' answers say and are drawn with (`xtask/src/site_copy.rs`: empty words, em dashes, decision numbers, an API route on a page for people, a marketplace that offers what nothing can install yet, one closing title for two pages, a colour, token or font weight the site does not have), an element's rule outside a layer where Tailwind is used, a sheet of the dashboard's or the MCP pages' that lets the reader's font draw an id's letter as another sign (`xtask/src/font_letters.rs`), an HTTP client of `ureq`'s that a program or an adapter makes for itself and not with `weft_reach::Trust`, however it is spelled, but in the files listed with why they may, each of which must still make one (`xtask/src/security/one_client.rs`), a client those files make that does not say, in the calls on its builder, that it keeps no idle connection (`.max_idle_connections(0)`) or for how long (`.max_idle_age(…)`) (`xtask/src/security/idle_connections.rs`), and each check made for a hole a review found (a file in `xtask/src/security/`: the build finds it, so adding the file is all it takes) (`cargo xtask check`) | Yes | Yes |
| Rust rule pack (`.unslop/`, decision 0130, in `cargo xtask check`): ast-grep's rules, each against its cases, and a Rust rule against those of them that await something written in three other everyday ways too, and of them that name something with 400 statements after the first `let` and with the value bound beside another (`let (x, _beside) = (X, 0);`, and `let (_, x) = (0, X);`), and of them that call something as a statement by itself with its answer kept under a name (`let _kept = call(..);`) (`xtask/src/rule_pack_spellings.rs`; `# Let off "<way>": <why>` above a case is the exception), and a Rust rule's cases asked again with `// why` and with `/* why */` under an attribute, each case to refuse in a `#[test] fn` and in a `#[cfg(test)] mod` and each case with an attribute of its own as it is, where the rule has to say the same as without (`xtask/src/rule_pack_attributes.rs`), and a place a rule names (`nthChild`) counted without the comments, and the past mistakes those looks were written for, tried with ast-grep itself as CI's test job has none (`xtask/src/rule_pack_past.rs`), then every Rust, TypeScript, JavaScript and Python file: a value named as a secret in what prints or logs (the log-redaction lint), a lock taken again inside the block of the condition that holds it, a write to the job queue around its traced wrapper, a port counted on after its listener was closed, a folder given a name in the system's temporary one, a process id a test's stand-in writes in place (`process-id-written-in-place-*`), a fixed sleep in a TypeScript or JavaScript test (`test-sleeps-a-fixed-time-*`), a count by hand of who waits for a lock (`waiting-counted-by-hand`); an exception is a `// ast-grep-ignore: <rule>` (`#` in Python) that says why | Yes | Yes |
| No migration the base has edited or removed (decision 0112) | | Yes |
| clippy with `-D warnings` and the deny lints | Yes | Affected crates |
| Unit, property, contract (fakes, and Postgres on a throwaway server), conformance tests (nextest) | | Affected crates |
| The change's own Rust tests, scenarios and tests of scripts on a busy machine (`cargo xtask shake`, the job `shake`): each test in a Rust file the pull request adds or edits, and each `weft-features` scenario `cargo xtask scenarios` names for it (all of them side by side in one process), and each test of a script under `tools/` it adds or edits that no script under `web/` runs (the files side by side), ten runs beside ten endless loops a processor, or as many as fit in 45 seconds, in equal parts for the kinds there are, the scripts' tests last. Where nothing had come to its end by then it goes on until something has, three minutes in all at most, and is red when nothing did: what was not tried is no pass. Before the loops, the chosen Rust tests of each test program that has two or more run together in one process, as `cargo test` runs them: ten times, or as many as fit in 10 seconds for all programs together, and once at least; a program that does not end is stopped and red. Then each of them runs alone with the clock 0.7 seconds later from its look 2 at it on, from look 3 on, and so to look 14 (`xtask/src/shake_clock.rs`; `cc` builds what moves the clock, and a build that fails is red), for 30 seconds in all at most: one that fails all four times at a look, and neither time without, is red, and what did not get its turn or its end by then is named as not tried and is not red. Then each runs once more, six at once for each processor, with the first `rename` and the first `accept4` of every thread held up for 0.7 seconds by `strace` (`xtask/src/shake_held_up.rs`), for 60 seconds in all at most: one that fails so runs three more times by itself, and three with nothing held up, and is red when it fails alone and not each time with nothing held up (as one that needs `sudo` does, which `strace` keeps from being root: it is named as not tried), and what had not come to its end by then is named and is not red. The programs a test starts are not held up. Where there is no `strace` that may trace it is left out and said, and in CI that is red: `ci.yml` installs it. Of the scripts' tests each file that had not come to its end goes on so, and one that never did is named as not tried and is not red: some take longer here than a run gets. Compared with the `main` the run merged into, not with the base GitHub names, which often trails it. `cargo xtask gates` and `affected` leave it out: its loops starve everything else. Red: run what it names with `cargo xtask shake --test <name>`, `--scenario <file>:<line>` or `--script <file>` and let it wait for what the code itself says, or hold its clock (`ManualClock`; for a script `date` and `sleep` in `PATH`, or node's timers); a wider limit is no fix. Red because tests fail with each other in one process: they share a static, a folder or a port; give each its own, or let them take turns on a lock. Red because the clock was later: hold it, or give the code a function that says whether to go on. Red because a thread was held up: wait for what the test needs itself, let the stand-in answer inside the wait, or hold the clock. An older test in a file you edit counts too: mend it here, or in a pull request of its own that goes first. The tests of `weft-adapter-runc` and `weft-adapter-buildah` are left out, and `none failed` says nothing of them: the last lines name those the change itself adds or edits, by their own lines (`xtask/src/shake_edited.rs`), count the others of the same files, and give the command that runs one, and for `weft-adapter-runc` the one that runs those named (next row) | | On pull requests alone, when one adds or edits a file with a test that runs there, a scenario of `weft-features`, or a test of a script |
| The change's own container tests on a busy machine (`cargo xtask shake --containers`, the job `shake_containers`): the tests of `weft-adapter-runc` that the pull request itself adds or edits, by their own lines, as root, ten runs beside ten endless loops a processor, or as many as fit in three minutes; where one of them had not come to its end by then it goes on until each has, five minutes in all at most, and is red for one that never did. The others of the same files are not run, as with them each got one run or none: the last lines count them. The job installs what `containers` does, and is red without runc, pasta, root, or what a test needs of CRIU, systemd or gVisor; elsewhere a test that needs one of those three is left out by name. Compared as `shake` is; `cargo xtask gates` and `affected` leave it out too. Red: run what it names with `cargo xtask shake --test <name>` and let it wait for what the runtime itself says, or hold its clock; a wider limit is no fix. Not named: a test a macro makes, and `weft-adapter-buildah`'s | | On pull requests alone, when one adds or edits a test of `weft-adapter-runc` |
| The change's own dashboard scenarios on a busy machine (`cargo xtask shake --dashboard`, the job `shake_dashboard`): those `cargo xtask scenarios` names for the pull request, ten runs, or as many as fit in three minutes, each on new control planes and stand-ins (`web/dashboard/tests/again.mjs`), beside one endless loop a processor: with ten a sound one is over its time. Compared as `shake` is; `cargo xtask gates` and `affected` leave it out too. It keeps no file of a run that failed. Red: run what it names with `cargo xtask shake --dashboard --scenario <file>:<line>` and let it wait for what the page itself says | | On pull requests alone, when `cargo xtask scenarios` names a dashboard scenario |
| Cucumber features in `specs/features` (one nextest test in `weft-features`, which divides its scenarios over CI's parts itself). A step gives what it tests no limit written as a number, in a `*_timeout:` field (`xtask/src/timed_waits.rs`, in `cargo xtask check`) | | When a scenario or anything the runner uses changed |
| Coverage (decision 0113): each gated crate's own tests run at least 90% of its lines (domain, application) or 75% (adapters), cargo-llvm-cov, last, in place of those crates' plain test run | | The gated crates a change has files of; every one with no base |
| Changelog (decision 0110): `CHANGELOG.md`'s shape in `cargo xtask check`, and nothing under `## Unreleased` that a merge left there (an entry twice, the end of an old one under a new one); a change to a scenario or the contract's catalog with no `Changelog:` line in its own commits fails the run, and so does a change to the file that is not a release's new section (`xtask/src/changelog_gate.rs`), and one with a note and neither a `Walk: <area>: <step>` that names a step there is nor a `Not walked: <why>` (decision 0237, `xtask/src/changelog_walk.rs`; CI asks it in its plan job, the one with the history). Before that `.githooks/pre-push` asks it of each commit pushed to a branch other than `main`, and `cargo xtask check` of `HEAD` when nothing is uncommitted, but not on GitHub Actions (`xtask/src/changelog_push.rs`); where git cannot say what the branch brings to `origin/main`, both say so in a line and let it through | Its shape | Yes |
| Semgrep with Weft's own rules (`.semgrep/`, decision 0119): a secret in a derived `Debug`, a blocking call in async code, TLS checks off, shell or SQL built from values, a world-writable mode, randomness not from the OS, a secret compared with `==`, a workflow running what a pull request wrote, HTML from a string, a tool's page of weft.sh that calls `fetch` itself; an exception is a `nosemgrep` that says why | | The files a change touches that it reads, beside clippy and the tests; every file, and each rule against its fixture, when `.semgrep/` or `.semgrepignore` changed |
| cargo-deny: licences, advisories (cargo-audit's RustSec database, decision 0119), bans, sources | | When a manifest changed |
| cargo-machete: no crate declares a dependency it never uses (decision 0126) | | Yes |
| A test file that nothing in CI runs, by its name (`xtask/src/test_files.rs`, in `cargo xtask check`): one of a shell, Python or Node program that is neither in `tools/lib/` or `tools/factory/`, nor a `*.test.mjs` under `tools/`, nor what a script of `web/` that a gate starts names (`Suite` in `xtask/src/web_suites.rs`) | Yes | Yes |
| Clean build time (decision 0163): this tree and its base built from nothing, one after the other on one runner; more than a tenth longer needs a maintainer's sign-off, a `Build-time-signed-off-by: <who>, <why>` trailer on a push to main (an agent writes it only with the maintainer's word for that change) or the `build-time-signed-off` label on a pull request | | In `build-time.yml`, beside CI, when a manifest, `Cargo.lock`, `rust-toolchain.toml` or `.cargo/` changed |
| TLA+ model check, including every `must-fail` config breaking, and the rows a model prints being those of its `<Name>MC.rows` | | The models a changed spec reaches (`xtask/src/specs.rs`), and `CloudLimit` when `.github/workflows/ci.yml` or `xtask/` changed; every model when `tools/check-specs.sh` changed, on runners of their own (the leg `specs`); the test of its `--drop` when that script or `tools/drop-rules/` changed, in `lint` |
| Dashboard (`web/sdk`, `web/ui`, `web/dashboard`, decision 0042): the SDK's and `web/ui`'s tests, every package's types, the static build, the browser features in `specs/features/dashboard/` (Playwright against the real control plane, in three shards, axe at desktop and phone widths, no sideways scroll, plus WEF-84 guardrails: UA buttons, controls drawn as their classes say, XHR 4xx/5xx, console/`pageerror`, five-width overflow, list/picker alignment via `@weft/guardrails`), the JavaScript budget | | When those, the contract, the control plane's HTTP layer, the GitHub, Hetzner, Vercel, S3, SMTP, DNS and Stripe stand-ins, what the web packages share, or how the web gates run changed |
| Web lint (decision 0128): ESLint (JavaScript's, typescript-eslint's, Astro's and React's hooks rules), Prettier's layout and Unslop's TypeScript rule packs (`unslop check`, `web/unslop.config.json`, decision 0129) on every web package, `pnpm --dir web run lint`, beside clippy and the tests as Semgrep is; then the walk's tests that open a browser (`pnpm --dir web run test:walk`), as Playwright is installed with the web packages: xtask's own test runs the walk's others | The lint, when the commit holds a file in `web/` | When anything in `web/`, what those tests import from `tools/walk/`, or how the web gates run changed |
| App SDK (`web/app-sdk`, decision 0105): its tests (its routes held to the contract's), its types and the declarations it ships checked as an app would import them, and what `npm pack` would publish | | When `web/app-sdk/`, `web/sdk/src/operations.ts`, what the web packages share, or how the web gates run changed |
| Marketing site (`web/site`) and the docs it renders at /docs: build, the scenarios in `specs/features/site/` (Playwright: every call to action sends its event, copy rules, attribution, every link in the guides leads somewhere, axe at desktop and phone widths, no sideways scroll, plus WEF-84 guardrails via `@weft/guardrails`), Lighthouse as a phone (performance and accessibility ≥ 95, LCP < 1.5 s) on every page a change can move: a guide alone moves only the page it renders at, `README.md` moves `/docs`, the agent skill (served as text), `docs/openapi.json`, `site_tools.txt`, the domain's cron parser and what answers the tools' pages none (`xtask/src/site.rs`) | | When `web/site`, `specs/features/site/`, `skills/`, `docs/quick-start.md`, `docs/guide.md`, `docs/self-hosting.md`, `README.md`, production's Caddyfile, `docs/openapi.json`, `bins/cli/src/site_tools.txt`, `crates/domain/src/cron*` (what the cron page is held to), the control plane's `/api/tools/*` handlers, `crates/adapters/config-vercel`, what the web packages share, or how the web gates run changed |

A check that reads another program's language (shell, Python) is compared with that program in its own test, on lines the
test puts together: for one line of shell copy `xtask/src/e2e_env_bash_tests.rs`; for whole scripts call `Check` of
`xtask/src/asks_bash.rs`, as `xtask/src/tools_lib_quotes_bash_tests.rs` does.

**A new check is tried on its mistake written the other ways too**, each a case of its tests: bound to a name first, handed
to another function, with one more step behind it, in a macro, last in a `case` arm, over several lines, as a path from
another folder. The line that made it necessary is one spelling, and the next agent writes another. The harmless line that
looks most like it is a case as well. `cargo xtask check` writes some of these ways by itself, for ast-grep's Rust rules
(`xtask/src/rule_pack_spellings.rs`). **What a check looks for and cannot read is a problem that names the file**, never
passed over without a word; what it still does not see, its note says.
A check that treats a test's file otherwise than what ships asks `TestFiles` (`xtask/src/only_tests_build.rs`), which reads
the `mod` that names the file, and never goes by the file's name.
A rule about tests goes into the rule pack: Semgrep reads none (`.semgrepignore`), and its fixture passes all the same.

"Affected crates" means the crates a change touches and every crate that depends on them, tests included.
A change to a global input runs everything: `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `rustfmt.toml`,
`.cargo/`, `.config/`, `.unslop/`, `.github/workflows/ci.yml`, `xtask/`, except the web gates and TLC, which a
Rust-wide input leaves alone: they build with Node, and TLC reads the specs and nothing else. How the web gates run is
`ci.yml` and the part of xtask that runs them (`gates.rs`, `site.rs`, `dashboard.rs`, `app_sdk.rs`, `web_rules.rs`,
`web_suites.rs`, `background.rs`; `web_lint.rs` runs the web lint alone), not its fuzz, mutants or coverage commands; of those, the
files that run web gates alone (`site.rs`, `dashboard.rs`, `app_sdk.rs`, `web_rules.rs`, `web_lint.rs`, `web_suites.rs`) change nothing
a Rust test sees, so they run xtask's own tests and the web gates, not every crate's. A change to one of
xtask's checks runs xtask's tests and no other crate's, as every run holds every file to it anyway; a new check's file
joins that list. A change to the rule pack (`.unslop/ast-grep`) runs no crate's tests, xtask's neither, as `cargo xtask
check` holds the pack at every run: its cases, its names (`<id>.yml`, `<id>-test.yml`) and the release it is pinned to.
Only the few files of it that a test of xtask's reads by name (`READ_BY_TESTS`) start xtask's. GitHub's other workflows
and `.github/deploy` run the tests that read them.
`xtask/src/affected.rs` holds those lists; a crate that reads files outside its own directory at compile time is
listed there too (`READ_BY`), so a change to `specs/tla` reruns the domain's conformance test
(not one to a model's `.md` alone, which no test reads).

The heavy suites run in `.github/workflows/heavy.yml`, never on a push: every night on `main`, the mutants on Sunday
alone and in a run of their own (`nightly.yml`, decisions 0243 and 1481), and by hand. What fails on `main` is an issue. They are the domain's mutation
score (cargo-mutants, at least 70%), every fuzz target for 20 minutes (cargo-fuzz, decision 0117; each target's seeds
and every input a fuzzer found run on every affected run, in `weft-fuzz`'s own test), the upgrade test, which installs the two releases before, upgrades to this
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
RustSec's advisories as they are today, the Zola pins, every Zola archive an agent would fetch that GitHub keeps no
digest of summed again as GitHub serves it and held to `zola.sums` (`tools/program-pins.sh`, decision 0157), what
GitHub asks of a merge to `main`, a setting made by hand, held to the checks and rules this repository counts on
(`tools/branch-rules.sh`, which runs by hand too and changes no setting: its list is the one to change when a check becomes
required or no longer is), and the
walk, all of Weft on one machine used as people and their agents use it, failing on any step that does not do what it says
(`tools/walk.sh steps`, decision 0243; the run's page says which, its artifact `walk` holds what each said, and
`walk-steps` how each ended; what `main` answers otherwise than at the walk before, kept as `walk-answers`, is on that page
too and fails nothing). Each runs alone with `-f 'inputs[suites]=<name>'`. A release waits on three
of them passing on its own commit: conformance, upgrade and load (decision 0174). It also asks for the walk, passed on
its own commit or committed by somebody (`tools/lib/release-walk.sh`). Real-vendor contracts run on demand in
`.github/workflows/vendors.yml` (decision 0125): each port's contract, unchanged, behind a cargo feature of its adapter,
against the real vendor the maintainer's secrets name (`-f 'inputs[vendors]=openssh bucket'`), each case in a place of its own
that the run removes; OpenSSH needs no secret.

## CI budget

CI minutes are a cost we keep as low as possible without lowering the bar. What a change reaches is run here and
not before the push (decision 0250).

- Legs side by side, each a runner of its own (`xtask/src/legs.rs`, decisions 0208 and 0215): `lint` (every gate that
  runs no Rust test and no browser), `rust` (the crates' tests, in two parts, each with its share of the scenarios
  beside its other tests, `xtask/src/parted.rs`), `shake` (on a pull request alone: its own Rust tests,
  scenarios and tests of scripts on a busy machine), `shake_dashboard` (the same for its dashboard scenarios), `shake_containers` (the same for its container tests), `containers`, `coverage`,
  `specs` (every TLA+ model, only when how TLC checks them changed, on a runner for each 150 configs,
  `xtask/src/tlc.rs`), `site`, and `dashboard` (two runners of three shards each, split scenario by scenario,
  `web/dashboard/tests/shards.mjs`). `cargo xtask plan --base <commit>` says once which of them the change
  reaches, and the rest do not start. The required job is still named `gates`, for the ruleset that requires it
  (`tools/branch-rules.sh` has the whole list): it always runs, and passes a skipped leg only where the plan said `false`. A new leg is judged there,
  or `cargo xtask check` fails. The rust step has eighteen minutes when it runs crate tests, fourteen otherwise, and
  its job twenty-five, so that a green run is never killed for the time its caches take (run 50892613474); the check
  holds both floors. A laptop still runs every gate in one process (`cargo xtask gates` / `affected`). Linux jobs take
  `vars.WEFT_LINUX_RUNNER` when set, else `ubuntu-latest`.
- The rust leg's two parts, on runs that test every crate: with all scenarios in the second (run 51537379887) their tests
  took 106 and 219 s and their jobs 304 and 441 s; with the scenarios divided (run 51543043073), 143 and 161 s, and 365
  and 376 s.
- `factory` (`factory.yml`, decision 0242) is what a merge waits for besides: `review-pass` on, and QA's and the
  reviewer's PASS on the newest commit, or on one that only merges of `main` came after, with `Architecture: sound` for a
  change to the rules, the checks or the pipeline. Until the label is on, the check is not there: a run
  whose event does not have the label asks for the labels as they are now (the job `labels as they are now`), because GitHub
  starts the runs of two labels in any order. Red is no fault in the code, and does not count as CI. It takes seconds.
- Beside CI on a pull request also `cla.yml`, a two-minute job that reads no code: whether the author signed `CLA.md`
  (decision 0110), and, for a change to what the build compiles with (a manifest, `Cargo.lock`, the toolchain,
  `.cargo/`), `build-time.yml`: two clean builds, about eight minutes (decision 0163), again for each push and for its
  sign-off's label, and for no other: a workflow that starts on labels keeps them apart in its `concurrency`
  group, if it has one, and one on pull requests their commits (`xtask/src/workflows_triggers.rs`), also with
  `cancel-in-progress: false`: GitHub still ends the run that waits. On `main`, and by hand, each of its runs has a group of
  its own (`github.run_id`) and goes to its end, since it alone measures its push: the same file refuses a workflow in which
  a run that is not of a pull request can end one that is going on `main`; one that waits can still lose its place, so a
  workflow that measures each push needs a group for each run. For a change to the scripts or
  `xtask/` also `mac.yml`: the static checks and `xtask`'s tests with a Mac's own bash, Python and tools. It is no job of
  `gates`, and a merge does not wait for a Mac that never comes: red counts only from one that ran. So a push to `main` that changes the
  same folders runs it again, one run at a time, and no merge or deploy waits for that either: a run there that a Mac took
  and that failed opens the issue "The Mac run of main failed", or adds to the open one. One no Mac took starts a new run of
  `main`, six in a row at most (its job `mac-again`, decision 1011), unless another is not over or an open issue has `stop-all`.
  The sixth opens the issue "No Mac came for main", and the next run a Mac took closes it. A run on `main` checks `main` as it
  is when a Mac takes it, whichever push it is of, and the issues name that commit (decision 2199).
  One that passed with a step over four fifths of its limit does the same with "The Mac run of main is near its limit".
  A step that hangs fails by its own limit, as the job's would end it as `cancelled`, like one no Mac took. On `main`,
  `deploy-build.yml` builds what weft.sh runs beside CI, and `deploy.yml` ships it once CI is green (decision 0215).
- `walk` (`walk.yml`, decisions 0270 and 0526) uses the app as people do, for a pull request out of draft: the areas of the walk that
  its own change reaches (`tools/walk.sh changed`), again after each push. Of a draft it walks only the areas whose own files
  (`tools/walk/areas/<area>.mjs`) the draft changes; in any other draft `walk-build` looks, and ends in seconds. `walk-build` chooses them, places them on at
  most four runners (`tools/walk/spread.mjs`: the longest first, by the newest night's times) and builds once for all, each
  `walk-runner (<n>)` walks its share, and `walk` adds up and names every area no runner answered for. Until they are over
  there is no check `walk`; the factory's scripts leave out all three names. Measured on five merged changes, queue included: 9 to 17
  minutes, where the longest single area (`buttons`, `meanwhile`) sets the end and a fifth runner brings nothing. It does not look at the other
  areas, nor at what a script cannot judge: whether a screen is good, or whether what is new does what was asked. A step
  marked `known`, or that fails in the newest night's walk of `main`, is not held against the change. It is no job of `gates`,
  no merge waits for it, and QA reads it (`docs/working/factory.md`). The whole answer, with no log and no artifact:

  ```sh
  gh api 'repos/Weftsh/weft/commits/<commit>/check-runs?check_name=walk' --jq '.check_runs[] | "\(.id) \(.status) \(.conclusion)"'
  gh api 'repos/Weftsh/weft/check-runs/<id>/annotations?per_page=100' --jq '.[] | "\(.title): \(.message)"'
  ```

  One area again by hand, where all it heard can be read (`target/walk/said/<area>.txt`): `cargo build -p weft-control-plane
  -p weft-agent -p weft-router -p weft-cli`, then `sudo env "PATH=$PATH" WALK_ONLY="<area>" tools/walk.sh`; or every area a
  change reaches, built for you, with `sudo env "PATH=$PATH" tools/walk.sh changed`.
- Deploying and releasing hold keys, so they follow rules of their own, all held by `cargo xtask check`: an action is
  named by its commit, a checkout keeps no token, a secret goes to the one step that uses it, and no job that can reach
  a key runs a dependency's code or restores a cache. A release reaches its key on `main` alone, and builds and tags the
  commit its first job took (`xtask/src/workflows_release_commit.rs`). A change to a workflow says in its commit how long it takes on
  GitHub, before and after.
- Workflows and actions have one layout, the one our checks read, and `cargo xtask check` refuses any other with its line
  and how to write it: `xtask/src/workflows_layout.rs` holds it (#1802). A text over several lines that is no `run` holds
  no `:` and no `#`: the checks take its lines for keys and comments.
- An action of ours (`.github/actions/<name>`, `walk` for one) is held to what a workflow's steps are: actions named by
  their commit, checkouts that keep no token, `bash` with `pipefail` (each `run` says `shell: bash`, as an action has no
  `defaults:`), no line that loses a failure, nothing read of a step (`steps.<id>`) that did not run before, releases that come from a cache first, pnpm from `web/`, no bash script
  started with `sh`. `$(gh ...)`, `pkill -f`, a `date` asked for `%3N` (`xtask/src/date_millis.rs`, in every
  `*.sh`, flow and `tools/**/*_test.py` too), a `pip install` into the system's Python (`xtask/src/workflows_pip.rs`,
  in the scripts under `tools/` and `.github/` too), one of the repository's own files as the default of a variable
  (`${NAME:-$root/specs/tla}`: left set in a shell, it puts another file in its place; `xtask/src/own_files_by_name.rs`, in
  every `*.sh` and `.githooks/` too) and Semgrep's rule for expressions in a script are looked for in both,
  since each check that reads steps picks its files with `holds_steps` (`xtask/src/workflows.rs`). An action that is not
  there is refused, and so is any in a workflow that ships, whose rules read its own steps alone
  (`xtask/src/workflows_actions.rs`).
- Coverage measures only the gated crates a change has files of, in a leg of its own, in place of their plain test run.
- Only what a change affects runs (`cargo xtask ci --base <commit>`, see "Quality gates"). The base is the
  `main` a pull request is merged into, the first parent of the merge that is checked out (never the event's
  `pull_request.base.sha`, which often trails it: `xtask/src/workflows_base.rs`), or the newest commit on `main` whose
  run passed, so the changes of a run that gave its place to the next push, or of a red one, are checked by the next run rather than never; CI fetches only that one commit,
  never the history. Each leg takes the base from the job `plan`, and `cargo xtask check` refuses one that does not
  (`xtask/src/workflows_ci.rs`). An unknown base runs everything, and so does a push when GitHub does not say which commit passed.
  Nothing is skipped because it is slow: it is skipped only because its inputs did not change.
- Runs on pushes to `main` and on pull requests only; work-branch pushes run nothing. Before
  pushing, run `cargo xtask check` and the tests of what you changed (decision 0250). CI runs every gate the change reaches, in minutes
  and on a warm cache, and nothing merges before it is green. `cargo xtask affected` is the same set here, for when CI's
  answer has to be repeated by hand.
- `concurrency`: on a pull request each commit has a group of its own, since GitHub starts the runs of two pushes in any
  order, and `older-runs.yml` ends the older push's (decision 2184, `specs/tla/BuildTime.tla`). On `main` the run that is going ends;
  the run that comes last waits, in the place of the one that waited, and the newest one checks an older push's changes too
  (decision 0264, `specs/tla/MainDeploys.tla`). Where an older push's comes last, `main-again.yml` asks for the newest commit's
  run again, and so for its deploy (decision 2195).
- A CI run on `main` that fails at its first attempt has its failed jobs run again, once, unless a newer commit's run answers for it
  (`main-again.yml`, decision 0267). Its run's summary names what failed and links the first attempt's log. That failure
  still gets its issue and its fix. Nothing runs a test again inside a job, and a red pull request stays red.
- Every pull request starts CI, whatever it changes: `main` asks each for the check `gates`, and one that started nothing
  would wait for it for ever (#1617). One that changes only a model's words runs the static checks and nothing else.
- The runs of `warm.yml` all wait their turn (`queue: max`). One whose manifests, `warm.yml` or `tools/lib/warm-publish.sh`
  are not `main`'s by then ends in its first job (decisions 2201 and 2245, `specs/tla/WarmDependencies.tla`).
- A push to `main` that touches only markdown outside `docs/` (`**/*.md`) does not start CI, except `CLAUDE.md`, whose map is
  checked, `CHANGELOG.md`, whose shape is checked, `skills/`, whose agent skill the CLI's tests hold to the contract,
  the other copy whose words the static checks read (`CONTRIBUTING.md`, `ROADMAP.md`, `README.md`, `.md` under
  `web/site/src/` and `web/dashboard/src/`; `xtask/src/licence_words.rs`), and everything under `docs/` (its words read
  the same way, the guides weft.sh renders at /docs, decision 0104, and `docs/openapi.json`, which a test holds to the
  contract). Those words are read in every run; only what weft.sh renders or serves builds the site. The static checks
  also follow every link in every tracked `.md` file to another file, a folder or a section (`xtask/src/doc_links.rs`):
  one that leads nowhere is refused, and so is one written `[words][name]`. And they look up each setting (`WEFT_...`)
  that `README.md`, `web/app-sdk/README.md`, `skills/weft/SKILL.md` or a guide directly in `docs/` names
  (`xtask/src/guide_settings.rs`): its whole name has to stand in the code of `bins/`, `crates/`, `install/`, `tools/`,
  `web/app-sdk/src/` or `.github/`, where a test or a comment does not count. `WEFT_ROUTE53_*` asks for one that begins so. Those files
  may set nothing to a path in `/etc/weft` on a line without `agent.env` either: the control plane's user cannot enter it.
- Caches: the pinned toolchain (`rust-toolchain.toml`), Rust dependencies and the TLC jar come from caches;
  dependencies are saved only from `main`. Tools come as prebuilt binaries (`taiki-e/install-action`), never
  `cargo install` in CI, and from their project's release only when a cache named by their version has none: one refused
  download stopped a deploy (#628). `cargo xtask check` holds every such download to it (`xtask/src/workflows_downloads.rs`); a job
  that only restores that cache passes when another job of its workflow keeps the same one.
  Never build with the runner's floating stable: see "Known fixes".
- No scheduled workflow without the maintainer's agreement, which the heavy suites have (decision 0243). A new one goes
  to `workflow_dispatch` first, and keeps it: `cargo xtask check` refuses a `schedule` without one
  (`xtask/src/workflows_triggers.rs`), because GitHub starts a schedule hours late or not at all.
  `factory-restarts.yml` had a schedule at once (decision 0255), and that was not enough (decision 0260).
- GitHub bills each job rounded up to a whole minute, so the target is every run under one minute. A change
  that adds more than 30 seconds to a warm run says why in its commit message.
