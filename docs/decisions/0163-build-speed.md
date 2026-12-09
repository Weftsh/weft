# 0163: How the PRD's build speed rules are kept, and a clean build held to a tenth more with a sign-off

Date: 2026-12-09. Status: accepted.

## Question

The PRD's "Build speed rules": many small crates, with heavy dependencies kept in adapters; "mold linker, shared
sccache, cargo-nextest, cargo-hakari to unify features, cargo-chef for container layer caching"; a dev profile with
incremental builds, line-tables-only debug info and dependencies at opt-level 1; pull requests running check, clippy
and nextest on affected crates only, release builds on merge; and "CI time is a gate: affected PR pipeline under 10
minutes; a PR that adds more than 10% to clean build time needs a maintainer sign-off". Most of these were kept from the
first commit and none was written down, and nothing measured a clean build. Which does Weft keep, with what, and how is
the clean build held?

## Decision

- **Kept as the PRD says**: many small crates, each in a layer `architecture.json` declares, with every vendor's crate
  only in its adapter, so the domain and the application build without any of them; cargo-nextest; the dev profile
  (`Cargo.toml`: `debug = "line-tables-only"`, `incremental = true`, every dependency at `opt-level = 1`); affected
  crates only on a push or a pull request (`cargo xtask ci --base`), under ten minutes; release builds in
  `release.yml`.
- **rust-lld in place of mold.** Rust links with its own lld on x86_64 Linux by default (since 1.90; the binaries'
  `.comment` section says `Linker: LLD`), which is near mold's speed and needs nothing installed and no linker setting
  that would break a machine without it.
- **CI's dependency cache in place of a shared sccache.** CI restores what main last built (Swatinem/rust-cache, saved
  only from main), and a laptop keeps its own `target`. A shared sccache would need a bucket and its credentials on
  every contributor's machine and on CI, for what the cache already saves CI.
- **No cargo-chef**: it caches a Docker build's dependency layer, and Weft builds no container image of itself; its
  releases are static binaries.
- **No cargo-hakari yet.** It adds a crate every crate depends on, which turns on the features any crate asks of a
  shared dependency, so a build of a few crates (the affected gates pass `-p` for each) reuses what a build of the
  workspace made. Measured with Cargo's unit graph on 9 December 2026: of the 398 dependency builds the workspace makes,
  a build of one crate alone makes 5 again with other features for the domain or the application, 8 for the contract,
  16 for the control plane (tokio, hyper and ring among them), 26 for the router, 36 for the CLI, 38 for the agent
  and 44 for the Postgres adapter. That crate would cost more than it saves here: every crate, the domain included,
  would build what any other crate uses (tokio, hyper, the vendors' TLS), which is the layering `architecture.json`
  holds, and the domain's own build would grow from 28 units to hundreds. Cargo's own answer,
  `resolver.feature-unification = "workspace"`, unifies features the same way with no crate and builds only what each
  crate needs; it is still unstable (the pinned toolchain says "ignoring `resolver.feature-unification` without
  `-Zfeature-unification`"). Once Cargo makes it stable it is one line in `.cargo/config.toml`, and this decision's
  check measures it.
- **A clean build is held to its base's, plus a tenth.** `cargo xtask build-time --base <commit>` builds the base and
  this tree from nothing (`cargo build --workspace --locked`, each in a folder of its own, each with the toolchain its
  own `rust-toolchain.toml` pins, downloads done first), one after the other on the same machine, and fails when the
  tree takes more than a tenth longer. Times are only ever compared with one taken beside them: GitHub's runners differ
  from one another by more than a tenth. A tree over the line on the first measurement is built again, with its base,
  and judged by the sums, so one slow build on a shared machine does not stop a change alone.
- **Where it runs**: `.github/workflows/build-time.yml`, a job of its own beside CI (two clean builds do not fit in
  CI's ten minutes), started only by a change to what the build compiles with: a manifest, `Cargo.lock`,
  `rust-toolchain.toml`, `.cargo/`, or the check itself; and by hand, against any commit, for a change to code that
  might move it. On a push it holds the tree to the commit main was at before it; on a pull request, to its base.
- **The sign-off**: on a push to main, a `Build-time-signed-off-by: <who>, <why>` trailer on one of the push's
  commits; only maintainers push to main, and an agent writes the trailer only with a maintainer's word for that
  change. On a pull request, the `build-time-signed-off` label, which only a maintainer can add: there the author's own
  trailers count for nothing.

## Tried by hand

On this sandbox's machine, 9 December 2026, `cargo xtask build-time` on the toolchain 1.100.1:

- Against `HEAD`, the tree it was run in (the same code): 183.0 s and 181.6 s, −0.8%, within. Two builds of one tree
  differ by about a percent here.
- Against `b607709~1`, the commit before the last dependency was added (to `weft-adapter-config-vercel`), a day of
  commits back: 178.0 s and 191.0 s, +7.3%, within.
- Against `f0ebb04`, 761 commits and six days back: 112.0 s and 175.7 s on the first measurement, then 106.8 s and
  173.8 s, +59.8% on the sums, refused with the message that says how to sign it off.
- The same with a commit carrying `Build-time-signed-off-by: hand run, to see the trailer counted` on top: 111.5 s and
  177.0 s, then 109.5 s and 169.5 s, +56.8%, passed and named the sign-off.

Each run left no worktree and no folder behind.

On GitHub's runner, the push that brought the check to main (`5a1d347`, Build time run 48283761690): its base `e687e50`
built clean in 182.7 s and the tree in 179.8 s, −1.6%, within; the whole job took 6 minutes 28 seconds. The same machine built the same tree in 170 s one hour and 191 s
another, which is why times are only compared with a base built beside them.

## Consequences

- A change that adds a heavy dependency, a feature that pulls in another, or a toolchain that compiles slower shows
  its cost in its own run, and goes in only once a maintainer has agreed to pay it.
- Each such change costs about two clean builds of runner time (about eight minutes on GitHub's four processors),
  beside CI's run; a change to code alone costs nothing.
- A code change that slows the clean build is not caught on its own: the check is run by hand for one that might.
