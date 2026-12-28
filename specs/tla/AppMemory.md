# `AppMemory.tla`

## What it models

How much memory an app has set aside, and how that changes while it is deployed or moved, with its claims in
`AppMemoryClaims.tla` (decisions 0257, 1461 and 1846; `crates/application/src/{builds,builds_end,moving}.rs`, the lock in
`crates/adapters/postgres/src/pool.rs`, `bins/agent/src/limits.rs`; the code follows with epic #371): a person changing the setting at any time and rolling
back once, deploys that go live, fail, or are handed out again when their lease lapsed, their reports late or repeated,
a move because the app's server lacks the room, after which every deploy handed out before has the booked figure and
the say stays where it is, a drain's move, or one the autoscaler books for its own reasons, which leaves an app alone
whose newest deploy waits for memory, any of them cancelled at any point, or its server failing, after which the app
has the figure it had or the default, another app placed, growing and leaving at any time, and the agent holding a
process to its figure while what it uses changes. An app with nothing routed yet, as when its first deploy failed
(`FirstFailed`), is built on the server it moves to for memory before the switch, with the figure booked there, and
that move may be cancelled then

## What was checked

**Yes**, every CI run that touches a spec: every state of `AppMemoryMC` (88,542: two servers, two apps, three figures,
three deploys), of `AppMemoryTargetsMC` (55,581: three servers, two deploys, a process that uses any amount it may) and
of `AppMemoryFailedMC` (110,424: as the first, of an app whose first deploy failed), with liveness: no server promises
more than it has, set aside and booked; a change of figure never stops the live version; no less is set aside than it
went live with, or was given with another server since; no agent is told to hold it to more than is set aside; no
report but that of the deploy with the say changes the figure; a deploy gets the figure the setting says as it is
handed out, unless a move holds room then or a newer deploy was handed out before; no move of the autoscaler's hands a
deploy that waited for memory as it was booked the old figure; a server that cancelled a move for
memory is passed over for that deploy alone; the room such a move found stays until its deploy is handed out; and once
nobody changes the setting, the newest deploy is live with its figure set aside and its process held to exactly that,
or it failed, or it is ready behind a rollback, or it waits because only servers that cancelled a move for it have
room, or none. Fourteen naive versions must break: looking for room and setting it aside in two steps, setting less
aside as a deploy starts, any deploy's report setting the figure, changing it while a drain's move holds the old one,
lowering a process below what it uses, booking again where a move was cancelled, handing the waiting deploy to the
server the app is leaving, telling the agent what is set aside while the live deploy was given less, setting a live
deploy's figure at its first report or never, leaving the deploy with the say its own figure when the app has moved for
memory, so its next report gives the room back, setting the live deploy's figure aside again after the app got another
server with the default, handing a deploy out with the figure the app has whatever the setting says, moving an app whose deploy waits for memory
to even servers out (`must-fail-evened`), and taking the
figure that the target of a cancelled move built a deploy with for the app's where it stays: setting it aside with no
look for room (`must-fail-unbooked`), or telling the agent there (`must-fail-told`)
