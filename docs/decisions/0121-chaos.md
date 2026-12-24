# 0121: The chaos suite cuts real connections between real binaries, through a relay of our own

Date: 2026-12-08. Status: accepted.

## Question

The PRD's testing strategy asks for a chaos suite, nightly and before a release: "control plane down, S3 down,
reboot, partition". `specs/features/control-plane-down.feature` holds the first in the features runner, against the
real control plane and agent code with fakes behind them, but nothing cut a connection between running binaries,
waited out a real time limit, or killed a server's processes and started them again. How are the four outages made,
and what must hold through each?

## Decision

- **One script, `tools/chaos-test.sh`, run as the upgrade and load tests are** (decisions 0116, 0118): this tree's
  control plane on a throwaway Postgres, its agent and router run as a server runs them, moto standing in for the
  team's bucket, a static site, an app and the app's protected preview deployed through the CLI, and visitors on the
  site and the app from start to end. It carries out `specs/features/chaos.feature` (`@chaos`), says each step as it
  holds, and fails on the first that does not. The features runner leaves `@chaos` to it, and a test holds the
  scenario's steps to what the script says, word for word.
- **The outages are made where a server meets them.** The agent reaches the control plane, and the control plane and
  agent reach the bucket, through `tools/chaos-relay.py`, a TCP relay of our own that passes, cuts and heals:
  - **Control plane down**: its process stopped, so the agent's connections are refused at once; then started again.
  - **Bucket out of reach**: its relay takes every connection and never answers, as a bucket behind a network that
    drops packets looks, which is the harder case than a refused connection: each request waits on a time limit.
  - **Partition**: the agent's relay to the control plane does the same. Once it heals, the connections held
    through it stay held, never passing a byte or closing, as the far end has forgotten them by then: the agent must
    give up on them by its own time limits, as it must on a real network.
  - **Reboot**: with the control plane down, the agent, the router and every app killed at once (`kill -9`, and
    `runc kill` for containers), then the router and agent started again, as systemd starts them after a reboot.
  No `iptables` or `tc`: the suite runs on GitHub's runner without root, and the relay makes the same failures on
  the one path being tested, with nothing else on the machine touched.
- **What must hold.** Through each outage up to the reboot, every visitor is answered by the app they asked for, and
  the preview still sends a browser to sign in. After each, the server calls in again by itself and a deploy of the
  app serves its new answer. A deploy made while the bucket is out of reach builds and serves, its build waits on the
  server, and it reaches the bucket once the bucket answers. While cut off, the server is shown offline. After the
  reboot, with the control plane still down, the site and the app answer again from what the server kept.
- **Heavy, not per push.** The suite waits out real limits (a server is offline after 60 s without calling in, the
  agent gives up on a call after 50 s, the bucket after 30 s, and a waiting build is sent again each minute): about
  five minutes once built. It runs in `.github/workflows/heavy.yml` (`-f suites=chaos`) and by hand, as the CI budget asks.

## What it found

- **A build made while the bucket was away never reached it**: the agent tried once and forgot it. Builds the
  bucket does not take now wait on the server and are sent again each minute (decision 0046,
  `bins/agent/src/keeping.rs`).
- **A bucket that stopped answering held each request for half an hour** (the S3 adapter's only limit was the whole
  request's), and every build asks the bucket for a kept build and cache first, so a deploy waited with it. A
  bucket that has not started answering 30 s after a request was sent is now given up on (decision 0046).

## The first run that passed

662,913 visitor requests answered and none failed. With the bucket out of reach, a deploy was ready in 62 s where it
takes about 1 s (two 30 s waits, for the kept build and the build cache), and its build reached the bucket 70 s after
the bucket answered again. Cut off, the server was shown offline after 60 s, and it called in 46 s after the network
was whole (its call held through the relay given up on). After the reboot, with the control plane down, the site and
the app answered again within a second.

## Consequences

- A deploy made while the team's bucket is out of reach takes about a minute longer than one made while it answers.

- The suite needs Postgres, git, python3, openssl, curl and ss, as the upgrade test does, and moto's server, in a
  virtualenv as in the heavy job (`tools/lib/moto.sh` finds it there):
  `python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'`.
- Apps run as plain processes on GitHub's runner, which is not root, and in runc's containers where it runs as root.
- What it does not cover: a bucket that stops answering in the middle of moving a large object (each such request
  still waits out its half hour), and DNS failing, which a server meets only through its control plane's and bucket's
  names. The VM matrix (fresh machines on each supported OS) and the contract suites against real vendors are separate
  heavy suites still to come.
