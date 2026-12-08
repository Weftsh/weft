# 0123: The timed setup scenarios run on a fresh runner each, with this tree published as a release

Date: 2026-12-08. Status: accepted.

## Question

The PRD lists two Cucumber scenarios with a clock in them: "Connecting a fresh Ubuntu server over SSH installs the
agent in under 2 minutes" and "Self-host on a fresh server reaches first deploy in under 10 minutes". The features
runner holds every other promise against the real control plane and CLI with fakes behind them, in one process,
in seconds. Neither of these can be proved that way: what they time is apt, systemd, a download, SSH and a fresh
machine. Where do they run, and what does the clock measure?

## Decision

- **One script, `tools/timed-test.sh`, in three parts**, as the upgrade, load and chaos tests are (decisions 0116,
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
  - `self-host` (as root): `install/self-host.sh` run as its first line says, which installs Postgres from apt, the
    control plane, the agent and the router as systemd services; then the `weft` command it installed creates a
    project and deploys a folder to it. The clock starts with the script and stops when the site answers through the
    router on its address. Held to 10 minutes.
- **Each timed part on a fresh machine, never this one's.** Each installs Weft as a person's server has it, and takes
  it off again afterwards with `weft-uninstall` (decision 0063). It refuses a machine that has Weft on it already.
  In `.github/workflows/heavy.yml` (`-f suites=timed`) each part has a fresh GitHub runner of its own, which is a
  fresh Ubuntu server with systemd; GitHub's runner is the nearest to a customer's new box that costs nothing to
  start, and the VM matrix (decision 0121's "still to come") will run the same parts on each supported OS.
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

## Consequences

- The numbers on GitHub's runner include apt installing Postgres, near Ubuntu's mirrors; a server further from them
  takes longer, and the scenario holds the PRD's limit, not a typical time.
- The parts need root, git, python3, openssl, curl and ss, and `ssh-install` needs sshd; the heavy job installs
  openssh-server where the runner lacks it.
- What it does not time: installing over SSH on another machine across a network (the control plane and the server
  are one machine here, so SSH and the agent's first call are local), and a server whose OS is not Ubuntu's.
