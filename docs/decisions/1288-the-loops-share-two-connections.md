# 1288: The loops that work for many teams share two of the database's connections

Date: 2026-12-27. Status: accepted. It amends 0244 on who may have how many of the connections. Issue #1288, of epic #1287.

## Question

Some of the control plane's loops work for up to 32 teams side by side. Each had a limit on how much goes on at once and
none on how many connections that takes: the uploads' sweep had all ten while 32 teams had an upload to go, and whoever
opened a page waited for the pass. How many may the loops have?

## Decision

- **One set of places for these loops together: two, and one where the control plane may open fewer than ten
  connections** (`Database::loop_places`, a `Places` in `bins/control-plane/src/loop_places.rs`). The uptime checks keep
  two of their own (0055), since they have to be done within their minute.
- **Who shares it**: the uploads' sweep, the SSH keys given up (#1289), the builds of gone previews (#1291) and the
  webhooks' deliveries (#1290) now; then the autoscaler (#1292).
- **What is left of ten with all of them at work**: one listens, the uptime checks have two, these loops two. Five are
  left, as many as teams' and deploys' locks may take at most. With every lock held too, none is free for a moment. Agents
  have at most four of the five (1412), so one is left to a page while no lock is held; their reports take these too while
  idle (1416).
- **No place is held while anything but the database is waited for**: no bucket, server, cloud or endpoint, no team's
  lock and no second place. So no loop can stop another for good, and one slow bucket costs nobody a place.
  `Places::ask` has a place for one thing asked: before a bucket is asked it is given back, and after it one is taken
  again.
- **A place covers its connection until that is back in the pool**, its last ping with it (`on_one_connection`).
- **Waiting for a place is nobody's fault.** The 20 seconds a team's bucket has in the sweep, and the 60 in the pass over gone
  previews' builds, count only while the bucket is asked. What it let go of has its record removed in the same pass, however long that waits.
- **What is begun goes before what is not.** Where a crash between two steps leaves something nobody is told of, as a key
  that is forgotten and still let in by its server (0251), only one piece of work not yet begun waits for a place at a
  time (`Places::place_to_begin`). What is begun and asks again waits behind that one, not behind all that is due.
- **A wait for a place may outlast a lease.** So a webhook is POSTed only while its claim has more left than a POST may
  take, and is otherwise left for the next claim (`specs/tla/WebhookLease.tla`).
- **A control plane that is stopped waits for no place** with what it has to write down before it leaves: the teams of
  the servers it signed in to are told at once, over what connections there are.
- **A new loop that works for many teams side by side takes these places**, and brings a test that counts the most
  connections its pass has at once, through the relay of `database_trips_relay_tests.rs`. A loop that does one thing after
  another has one connection at a time and takes none.

`specs/tla/FolderUpload.tla` holds as it is: the archive goes first and its record after it. A place changes when a step
runs, not which steps there are.

## Why not

- **A set for each loop**: five of two are the ten connections again.
- **One place instead of two** would leave one free with every lock held, and make each pass take twice as long.
- **Fewer teams side by side**: two silent buckets would then keep every other team's uploads waiting.

## What is accepted

- A pass with much to do takes longer. With the database 70 ms away, one upload of each of 32 teams takes 5.2 s, where it
  took 1.6 s. `/v1/me` meanwhile takes 73 ms, where it took up to 758 ms. 200 webhooks take 38 s, where they took 10.
- Work that panics or is dropped gives its place back at once, its connection a ping later.
