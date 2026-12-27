# 1336: The router hands its own lines to the agent beside it, and never waits

Date: 2026-12-27. Status: accepted. Issues #269 and #1336, of epic #225. Extends 0939.

## Question

The router's own lines are to reach the control plane as the agent's do (0939), and the router holds no key. How do they get
to the agent, while visitors wait for the router and can make it talk as much as they like?

## Decision

- **A datagram socket, `<data>/lines.sock`**, apart from the one for freezes and wakes: one line a datagram, as JSON, with
  the router's release in it (`RouterLine` in `crates/contracts/src/wake.rs`). The agent's user alone may write to it. The
  router holds no key and calls nobody.
- **The socket is the switch.** The agent makes it as it is told to send and takes it away as it is told to stop. A router
  that finds none keeps the line to its journal, and so does one beside an agent of before this. Each time it is a new
  socket, and what comes from it is kept only if the switch has been on since before it was made: no line written while it
  was off goes out later (`RouterLines.tla`).
- **The router never waits**, as its lines are written while a visitor waits. It does not block: a line that finds no room,
  or nobody, or is over 16 KB is dropped and counted. Its journal alone says so, once a minute at most.
- **A buffer and a pace of their own in the agent**: 1,024 lines, and one batch of 100 every five seconds. That is half of
  what the control plane takes from a server in a minute, so visitors who make the router talk push out nothing of the
  agent's. A batch is of one release: two routers write while one takes over from the other.
- **The router leaves out the fields that may never leave** before it hands a line over; the agent cleans the rest (0252).
- **Where apps run as plain processes** (`WEFT_RUNTIME=processes`) an app is the same user as the agent, so it can write to
  the socket. What it could get out is what the list of modules, the list of fields and the cleaning let through: plain
  words and numbers under its own server and team, as a line of the router's.
