# `CloudLimit.tla`

## What it models

An account's server limit changed while servers are reserved under it (decision 0073; `crates/ports/src/clouds.rs`, both
stores): control planes reading the account and then reserving a server, servers removed, and a person setting the
limit, disconnecting the account or connecting it again at any moment

## What was checked

**Yes**, every CI run that touches a spec: every state of `CloudLimitMC` (4,614 of them: two planes, three server ids,
limits of one to three), deadlock checking on. Three naive versions must break: a reservation against the limit its
plane read before, a limit set below the servers kept, and an account disconnected on a look at its servers taken before

## What `CloudLimit` claims

- `NeverOverLimit`: an account never keeps more servers than its limit, however reservations, removals and changes
  of the limit interleave.
- `KeptInAnAccount`: a server is kept only while Weft holds its account, whose token alone removes it.

The store does each reservation, each change of the limit and each disconnect as one step under one lock (Postgres's
advisory lock, the fake's mutex), and the first claim needs both halves of decision 0073: a reservation counts against the limit the store
holds as it reserves, and a change refuses a limit below the servers kept. `CloudLimitMC.must-fail-stale.cfg` keeps
reservations against the limit a control plane read with the account, as before the decision: a limit lowered between
the read and the reservation is passed. `CloudLimitMC.must-fail-unchecked.cfg` lets a limit be set below the servers
kept. The race the first must-fail finds is a test in the Postgres adapter
(`a_limit_lowered_while_servers_are_reserved_is_never_passed`), which fails with the lock taken out.
`CloudLimitMC.must-fail-looked.cfg` reads that no server is kept and then removes the account, as before 22 December 2026:
one reserved between the two was made, and billed, in an account Weft held no token of. Its test is
`an_account_is_never_disconnected_from_under_a_server_being_made_in_it`.
