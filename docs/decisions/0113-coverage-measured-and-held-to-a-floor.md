# 0113: Coverage, measured and held to a floor

Date: 2026-12-07. Status: accepted; a leg of its own in CI since decision 0215.

## Question

The PRD's "Quality gates" ask for coverage with cargo-llvm-cov, at least 90% for the domain and the application and
75% for the adapters, on pull requests and merges. What is measured, how, on which runs, and how does it fit the
ten-minute run CI has (CLAUDE.md, "CI budget")?

## Decision

- **The share of a crate's lines its own tests run.** cargo-llvm-cov builds the workspace's crates with LLVM's
  instrumentation (its dependencies stay as they are) and counts by line. A crate's share counts the files under
  its own folder, leaving out its tests (`*_tests.rs`, `tests/`) and what only tests use (the testkit, the fakes).
  Lines, not regions or branches: what the PRD names, and what a person reading the report can point at.
- **Floors by layer**, read from `architecture.json`: `domain` and `application` 90%, `adapter` 75% (and `folders`,
  from 21 December 2026). The ports
  (traits), the fakes, the testkit, the contracts and the binaries have none: the PRD names none for them, and
  the binaries are held by the Cucumber features and the hand runs in `docs/e2e.md`, which coverage cannot see.
- **A crate's own tests, not the whole suite.** The domain is measured on its own and every other gated crate
  in one batch: every crate's tests run the domain's code, so measuring them together would credit the domain
  with lines only an adapter's tests reach. No other gated crate's tests run another gated crate's code.
- **It is a gate, `coverage`, the last one**, in `cargo xtask gates`, `affected` and `ci`
  (`xtask/src/coverage.rs`), and on its own as `cargo xtask coverage [crate...]`. A crate under its floor fails
  the run and is named, with its share. A measured crate's tests run once, under the coverage gate, in place of
  their plain run, so measuring costs the instrumented build and not a second run of the tests. The Postgres
  adapter's tests get their throwaway server and the container tests run under `sudo` as in the plain run.
- **What is measured**: on `gates` and a run with no base, every gated crate; on `affected` and CI, the gated
  crates a change has files of. A crate's share moves with its own code and its own tests; a change to a crate it
  depends on (the testkit's contract, say) can move it too, which the next change to the crate itself, or
  `cargo xtask coverage`, catches.
- **Before it measures, it cleans every workspace crate's artifacts in its target directory**
  (`cargo llvm-cov clean --workspace`), and again once it has its numbers. cargo-llvm-cov reads every test
  binary it finds there, so one left from older code counts its lines as never run, and a crate cargo built
  plain would be used as it is, uncounted (cargo's fingerprints do not see the instrumenting wrapper). Its own
  clean does not run under `--no-report`, which the gate needs to run the Postgres and container tests in turns.
- **Where it builds**: on a developer's machine in `target/llvm-cov-target`, apart from the plain build; in CI in
  the run's own target directory, so the dependencies the plain build made are used as they are and only the
  workspace's crates build again. Nothing instrumented is left for the cache.
- **Tools**: `cargo-llvm-cov`, `cargo-nextest` and the toolchain's `llvm-tools` component. CI installs the first
  two as prebuilt binaries and adds the component to the cached toolchain; a laptop without them skips the gate
  and says so; CI never skips it.

## Consequences

- Every gated crate is over its floor today. The domain's tests run 94.58% of its 7,124 lines, the application's
  92.62% of 5,665; of the adapters the lowest are the fetch adapter's (82.50%), the toolchains' (87.29%) and the
  SMTP adapter's (87.11%), the largest Postgres (94.09% of 4,771) and runc (89.17% of 1,791). The ACME adapter's
  were a fifth until its contract ran against an authority in the tests' own process (`stand_in_tests.rs`); its
  run against Pebble stays on demand.
- A run that changes a gated crate builds that crate and the workspace crates it needs once more, instrumented,
  in place of its plain test build: here the application alone, cleaned, built, tested and read, took 37 s.
- Measuring every gated crate took 223 s here (1,867 tests, the Postgres and container tests among them). A CI run
  with no base, started by hand, does that besides every other gate, so it has twenty minutes where a push or a pull
  request has ten. Since 12 December 2026 a push or a pull request whose plan has both Rust tests and a browser gate
  (the site's or the dashboard's) has twenty too, nineteen of them for the gates (`cargo xtask gate-minutes`): every
  crate's tests and every browser gate took 535 to 563 s on the runner, and a slower runner took one past ten minutes.
  A change to `xtask/` or `.github/` runs every gate but measures no crate (neither is gated); one that changes them
  and a gated crate together measures that crate on top of a full run, so they land apart.
- A gate that skips on a laptop without cargo-llvm-cov is caught by CI, which never skips it.

## Where it stands

Built. The gate's tests hold the floors by layer, the share counted from a crate's own files alone (a crate whose
folder name begins another's, `fs` and `fs-extra`, is not credited with its lines), a crate at its floor passing
and one under it named, and a crate with no lines passing; `affected`'s tests hold which crates a change measures.
By hand, `cargo xtask coverage` measured every gated crate, all over their floors, and `cargo xtask coverage
weft-adapter-acme` named the ACME adapter under its floor until its stand-in's tests ran. That run also found why the
gate cleans for itself: a test binary of the ACME adapter built from older code had been read with the new one,
and its 403 "lines" (the file has 321) came out at 47%; cleaned, the same tests read 92.23% of 206.
