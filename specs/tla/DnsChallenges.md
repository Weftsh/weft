# `DnsChallenges.tla`

## What it models

The values of an ACME DNS-01 challenge for the previews wildcard (decision 0101; `crates/application/src/challenges.rs`,
`crates/application/src/names.rs`): the routers of several servers each storing a value of their own at the one name,
waiting until it is published, having the authority check it and taking it out again, or dying with it stored until its
lease runs out; every control plane bringing the published values to the stored ones with no lock between them, a pass
reading what is published, then what is stored, then adding and removing one value at a time

## What was checked

**Yes**, every CI run that touches a spec: every state of `DnsChallengesMC` (19,287 of them: two routers, two control
planes), with liveness. Two naive designs must break: a pass that sets the name to exactly what it read as stored, and a
router that has the authority check its value as soon as it is stored

## What `DnsChallenges` claims

- `CheckedWhilePublished`: while the authority may check a router's value, DNS answers it.
- `NothingInvented`: nothing is published at the name that no router stored.
- `EveryLiveRouterDone`: a router that stays alive gets its value checked and takes it out again.
- `NothingLeftOver`: once every router is done, or dead with its lease run out, the name ends up answering nothing,
  and stays so.

A pass changes the published values one at a time, adding each it read as stored but not published and removing each
it read as published but no longer stored: a value is removed only once its router took it out of the store, which a
router does only after the authority answered. A stale pass can put a finished router's value back for a pass; the next
takes it down. `DnsChallengesMC.must-fail-exact.cfg` sets the name to exactly what a pass read as stored, as names are
set: a pass that read the store before a second router stored its value takes that value down while the authority
checks it. `DnsChallengesMC.must-fail-nowait.cfg` has the router ask the authority as soon as its value is stored,
before any control plane published it. Not modelled: that a dead router's lease outlasts a live one's check, which is
time (ten minutes against the 90 seconds an order waits for the authority).
