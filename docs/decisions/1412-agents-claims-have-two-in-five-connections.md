# 1412: Agents' claims have two in five of the database's connections

Date: 2026-12-27. Status: accepted. It amends 0244 on who may have how many. Issue #1412. Since 1416
what else a server repeats is in the same share.

## Question

Connections went to whoever asked first. With a hundred servers and a build that none takes, pages stood in one line with
claims. How many may claims have, and what becomes of one past that?

## Decision

- **Claims for work and for deliveries together have two in five** (`Shares::claims`, `claim_places.rs`), their key's check
  included: the table is in 0244. One at least is always left that neither they, the listener, the uptime checks nor the
  loops (1288) may take. At ten that allows no more than these four.
- **One past the share waits in memory**, holding no connection, and is never refused for it. It subscribes to its team's
  changes before it reads, so it misses none (`specs/tla/ClaimPlaces.tla`).
- **What is begun goes before what is not**, as in 1288. A claim that hands out a build asks some fifty things: behind all
  other claims each time, its agent would give it up.
- **What a claim asks in a row it asks on one connection** (`in_places`): one ping, not one a statement. An idle server's
  turn went from 14 trips to 10, and from 20 to 13 while a build waits and a release goes out.
- **No place is held while anything but the database is waited for**: a change, a team's lock, GitHub, a bucket. Each is
  waited for in `without_a_place`, and the rest of a call's body as 1416 says. A new one has to be too, or it keeps every team's servers waiting.
- **A claim that has a team's lock asks without a place until it gives the lock up** (`PgLock`), then is in line again. In
  line with the lock it would keep whoever waits for that lock waiting as long: its team's checkout, and with ten
  connections, where one deploy at a time goes live under a lock, every team's deploys. A claim takes the deploys' locks
  alone, so no more ask past the share than there are of those: one at ten, four at most.
- **A transaction's connection is back two pings after its place.** Nobody can wait for those.
- **A control plane that stops closes the places**: claims go on without, and are answered (`answer_claims`).

## Measured

Flow 210 on one stack: two teams of 50 servers and 50 projects, ten connections, 70 ms a trip, a build waiting in each team, a
release in stages.

| | Before | Since |
| --- | --- | --- |
| `projects.list`, middle and highest | 192, 479 ms | 151, 199 ms |
| `servers.list` | 196, 584 ms | 150, 239 ms |
| A Variables tab never opened, thirty tries; over 500 ms | 607, 982 ms; 19 | 398, 652 ms; 2, the first two |
| A claim's wait for a place | none | 10.2, 16.1 s |
| A promote until its server serves it | 1.8–4.6 s | 1.5–9.4 s |
| The same three seconds after another | 2.0–5.1 s | 9.6–12.3 s |
| A deploy until it is served | 16.7–20.8 s | 16.7–20.0 s |

With nothing waiting and the release gone out, a claim waits 0 in the middle and 0.5 s at most.

## Why not

- **A place for each statement**, with its ping: tried first. Claims waited half a minute, and servers read offline.
- **More than four of ten**: none would be left to a page while the loops and the checks are at work.

## What is accepted

While a claim judges a deploy its team's plan holds back, that lock and its holder may have the connection otherwise left to
pages. It asks the database alone, a few statements a deploy, and a page waits no longer than for those.

With the share full a claim begins some ten seconds late, half of the time it is held for, and a promote made meanwhile
reaches its server as late (#1532). An agent waits 50 seconds for an answer, and a server reads offline after 60. Here ten
connections carry some 110 servers with nothing to do before claims wait: more servers want more connections.
