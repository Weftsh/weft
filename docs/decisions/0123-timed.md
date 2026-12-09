# 0123: The timed setup scenarios run on a fresh runner each, with this tree published as a release

Date: 2026-12-08. Status: accepted.

## Question

The PRD lists two Cucumber scenarios with a clock in them: "Connecting a fresh Ubuntu server over SSH installs the
agent in under 2 minutes" and "Self-host on a fresh server reaches first deploy in under 10 minutes". Its goals, and
Phase 1's gate, add two more: "Connect a server to first live URL in under 5 minutes; later deploys under 3 minutes for
supported frameworks". The features
runner holds every other promise against the real control plane and CLI with fakes behind them, in one process,
in seconds. Neither of these can be proved that way: what they time is apt, systemd, a download, SSH and a fresh
machine. Where do they run, and what does the clock measure?

## Decision

- **One script, `tools/timed-test.sh`, in four parts**, as the upgrade, load and chaos tests are (decisions 0116,
  0118, 0121). It carries out `specs/features/timed.feature` (`@timed`), says each step as it holds and how long it
  took, and fails on the first that does not. The features runner leaves `@timed` to it, and a test holds the
  scenarios' steps to what the script says, word for word.
  - `build` (not timed, as a user who has cargo): this tree built (a debug build, for the machine it runs on, named
    for the release's target), packed and signed as the Release workflow packs and signs one, with a release key made
    for the test, and served from 127.0.0.1 as GitHub serves a release's files. Nothing else is stood in for: apt's
    packages and Postgres come from where a person's server gets them.
  - `ssh-install` (as root): an sshd of the test's own on 127.0.0.1, as a fresh server's (root by key alone), and a
    control plane with its data in memory that may reach servers at private addresses. The clock starts as the
    server is connected (`weft servers connect`); the key Weft answers with is added, as the server's owner would add
    it; `weft servers install` runs; the clock stops when its agent calls in. Held to 2 minutes.
  - `first-live` (as root, added 9 December 2026): `ssh-install`'s steps, then a Next.js 15 app
    (`tools/timed/next-app`, its versions pinned by its lockfile, as a person's repository pins them) deployed with
    `weft deploy --folder` and built on the server from nothing: Node fetched from nodejs.org (decision 0090), its
    packages from npm's registry, `next build`, then `next start`. The clock runs from connecting the server
    to the page answering through the router at production's address, and is held to 5 minutes. Then the page is
    changed and deployed again; that clock runs from the deploy to the change answering, and is held to 3 minutes. The
    app is Next.js because it is the framework most of Vercel's users bring; it is sent as a folder rather than cloned from GitHub because the two differ by a clone of a few files, and a
    clone would make the run hang on a repository outside it.
  - `self-host` (as root): `install/self-host.sh` run as its first line says, which installs Postgres from apt, the
    control plane, the agent and the router as systemd services; then the `weft` command it installed creates a
    project and deploys a folder to it. The clock starts with the script and stops when the site answers through the
    router on its address. Held to 10 minutes.
- **Each timed part on a fresh machine, never this one's.** Each installs Weft as a person's server has it, and takes
  it off again afterwards with `weft-uninstall` (decision 0063). It refuses a machine that has Weft on it already.
  In `.github/workflows/heavy.yml` (`-f suites=timed`) each part has a fresh GitHub runner of its own, which is a
  fresh Ubuntu server with systemd; GitHub's runner is the nearest to a customer's new box that costs nothing to
  start, and the VM matrix (decision 0121's "still to come") will run the same parts on each supported OS.
- **arm64 servers too.** The PRD promises any x86-64 or arm64 Linux box, and the Release workflow builds both, but
  nothing else ever runs Weft on an arm64 machine. `first-live` and `self-host` run again on GitHub's arm64 runner
  (`ubuntu-24.04-arm`, free for a public repository): the install script picks the aarch64 release by `uname -m`, the
  agent fetches Node's `linux-arm64` build, and npm the Next.js compiler for arm64, as a person's arm64 server does.
  `ssh-install` is left to x86-64: `first-live` connects and installs the same way before it deploys.
- **Heavy, not per push.** It builds release binaries and installs packages: minutes, on a machine it changes.

## The first runs that passed

On GitHub's runners (heavy run 47971105012, at `0af1345`), each part on a fresh runner of its own:

- ssh-install: the agent called in 17.8 s after the server was connected.
- self-host: self-hosted in 32.7 s, Postgres installed from apt, and the site answered 33.0 s after the script began.

In this cloud sandbox, which has no systemd, each part ran in a mount namespace of its own, with `tools/e2e/systemctl`
standing in for systemd and the machine's own Weft files left as they were:

- ssh-install: the agent called in 4.7 s after the server was connected.
- self-host: self-hosted in 11.9 s (Postgres already installed here, given as `WEFT_DATABASE_URL`), and the site
  answered 12.1 s after the script began.

`first-live`, first tried in this cloud sandbox on 9 December 2026 as `ssh-install` was (with `/etc` under an overlay
that vanished with the run, and the installed agent given this sandbox's proxy to reach nodejs.org and npm): the agent
called in 5.1 s after the server was connected, the Next.js app answered 29.1 s after it was connected, and the change
answered 19.0 s after it was deployed. On GitHub's runners (heavy run 48287070359, at `5b02023`), each part on a fresh
runner of its own: `first-live`'s agent called in 22.2 s after the server was connected, the Next.js app (Node and its
packages downloaded, `next build` from nothing) answered 44.4 s after it was connected, and the change 16.7 s after it
was deployed; in the same run `ssh-install`'s agent called in 30.2 s, and `self-host`'s site answered 41.5 s after the
script began.

On GitHub's arm64 runner (Ubuntu 24.04, heavy run 48288287778's two arm64 parts at `bae08a3`, green on their first run,
with this commit built there): the agent called in 25.9 s after the server was connected, the Next.js app answered
51.4 s after it was connected and the change 19.1 s after it was deployed, and self-hosting's site answered 43.7 s
after the script began. The x86-64 parts of the same run: 56.7 s and 21.3 s for the Next.js app, 17.3 s for the agent
alone, 28.5 s for self-hosting.

## Consequences

- The numbers on GitHub's runner include apt installing Postgres, near Ubuntu's mirrors; a server further from them
  takes longer, and the scenario holds the PRD's limit, not a typical time.
- The parts need root, git, python3, openssl, curl and ss, and `ssh-install` needs sshd; the heavy job installs
  openssh-server where the runner lacks it.
- `first-live`'s times include downloading Node and Next.js's packages from the internet, as a person's server does;
  a registry that is slow that day makes the run slow, and the scenario holds the PRD's limits, not a typical time.
- What it does not time: installing over SSH on another machine across a network (the control plane and the server
  are one machine here, so SSH and the agent's first call are local), and a server whose OS is not Ubuntu's.
