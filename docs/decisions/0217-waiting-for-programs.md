# 0217: Waiting for another program has a limit, and a thread that lasts says when it ends

Date: 2026-12-21. Status: accepted.

## Question

The agent does one job at a time and changes its apps in one turn, and it runs other programs for most of it: git, runc,
runsc, pasta, `npm`. A `git fetch` from a server that went quiet held it for good: no deploy ran on that server until a
person restarted the agent, and nothing said why. A listener that ended (one connection taken while the server was out
of threads was enough) left the agent running with nobody to answer the router: no app froze or woke. Each was fixed
once before, where it was found. How does the next one not happen?

## Decision

- **Every wait for another program has a limit**, in one place: `weft-os` (`crates/os`), a crate of its own the adapters
  and bins may use and nothing pure may (layer `support` in `architecture.json`), because an adapter may not depend on
  another. `output_within`, `printing_within`, `status_within` and `wait_within` each take how long the program may
  take, and stop it with everything it started once it has taken longer. A fetch has `WITHIN`, and ends sooner after
  `SILENCE` with nothing received over HTTPS, both in `crates/adapters/git/src/lib.rs`; what a container runtime answers
  at once has a minute, and what makes, freezes or restores a container nine, as the agent waits ten for its runtime
  service. The limits are far above what the work takes: they end what hangs, not what is slow.
- **A thread meant to last as long as its process** is started through `bins/agent/src/lasting.rs`, with what happens
  when it ends: the agent leaves, and systemd starts it again, as it does when one of its loops ends (`held.rs`). A
  listener refuses the connection it has no thread for and takes the next (`weft_os::answer_each`), for the agent's
  socket and its runtime service's alike.
- **What a process prints is held to a size on the disk** (`weft_os::output`, decision 0185): what was sent is let go
  of, and of what was not, the newest 256 MB stay (`WAITING`). A project's whole log is held to that same constant
  (decision 0085), so no line is lost that the server would have kept once it was sent, and a test in the agent holds
  the two together. The disk's floor counts it as what the app wrote, as it does an app's files.
- **Held by the Rust rule pack** (decision 0130): `child-waited-on-without-a-limit` finds std's own waits, which take no
  limit, in the agent and the git, process and runc adapters, whatever the program is called there: a `status()` is
  taken for an HTTP answer's only by how it is read or by a name an answer has. `lasting-thread-nobody-watches` finds a
  thread whose body loops, started any other way. Neither reads through a call, or inside a macro's arguments: a thread
  that calls a function that loops is not found.

## Why

- A limit per call site is what there was, and the sites without one were the bug. One helper takes the limit as an
  argument, so leaving it out does not compile.
- `rustix`, already in the tree, polls the pipes and kills the group: no new dependency, and no `kill` program started
  for each, which is itself a program to wait for.
