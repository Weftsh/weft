# 0170: Replicas follow latency as well as concurrency

Date: 2026-12-10. Status: accepted.

## Question

The PRD's first level of scaling: "The agent adds and removes replicas of each app from request concurrency and
latency." Decision 0035 built concurrency: an app gets enough replicas that none has more than eight requests in
flight at the busiest moment the router saw. Latency played no part. An app that answers one request at a time (a
single-threaded server, a Python app with one worker) is already queueing at two in flight, and its visitors waited
four times as long at four, while the agent saw half a replica's load and added nothing. How does latency move the
count, without a wrong reading adding replicas nobody needs?

## Decision

- **Latency teaches each app's target, it does not count replicas itself.** Concurrency stays what the count is
  made from: wanted replicas are the busiest moment's requests in flight over what one replica takes. What one
  replica takes starts at eight (`TARGET_IN_FLIGHT`) and is learnt per app and revision from its answers
  (`Learnt` in `weft_domain::replicas`). Adding and removing go on as before: at once out, one at a time in after a
  calm minute, never fewer than one, never more than eight or than memory fits. A learnt target holds replicas in
  as well as out: an app that takes three is not scaled in while four are in flight.
- **Slower than the app is alone.** The router times each answer a replica gives, to its head (as the minute's
  p95 is timed, decision 0054), over the same last ten seconds of windows as the busiest moment (by when each window
  closed, so a router that reports more often, or once more as it stops, reaches back no less), and says for each app
  how many answers there were, how long the middle one took, and the most requests one replica had in flight at
  once (`RouterLoad.answers`). Ten answers or more given while no replica had more than one at a time are the app's
  calm speed. Ten or more whose middle answer took at least twice that, and at least 50 ms
  (`SLOWER_FLOOR`), while a replica had two or more, lower the target below that replica's busiest. The target only
  comes down while replicas are busy, and is forgotten once the app runs one replica and answers one at a time
  again, so a slow spell is learnt afresh at the next rise; a new deploy is a new revision and starts at eight.
- **The middle answer, not the 95th.** Queueing slows every answer; a few slow pages slow only the tail. A p95
  would read an app that serves one two-second report beside quick pages as full, and add replicas that do
  nothing for it. The middle answer doubles only when most requests wait.
- **Per replica, as the router saw it.** The busiest replica is the router's own count, not the app's busiest
  moment shared over today's replicas: for ten seconds after a scale-out, the windows still hold the moment
  before it, and dividing that by the new count would read the same slow answers as a busier replica each turn
  and lower the target again and again.
- **Lower floor than the servers'.** The server autoscaler's latency rule (decision 0093) asks for 200 ms and
  for requests half as frequent again, because a server costs money. A replica costs memory on the same server for
  as long as the app stays busy, and is removed after a calm minute; the floor is 50 ms, and no request rate is
  asked, since an app that is full answers no more often however many more ask.

No TLA+ model changes: nothing new acts at once. The count still comes and goes as `specs/tla/Replicas.tla`
holds it; only how many is wanted is learnt.

## Tested

- `crates/domain/src/replicas_tests.rs`: the calm speed, the target lowered below a slower replica's busiest, the
  floor and twice-calm thresholds, the target kept while several replicas run and forgotten on one calm replica,
  scale-in held by a learnt target, and a property that a learnt target is between one and eight and lowered only
  below a replica seen busier.
- `bins/router/src/load.rs`: each app's answers and its busiest replica reported over the windows, a replica
  busy since an earlier report counted as busy when it answers, nothing once the windows roll past, and ten
  seconds of them however often the router reports.
- `bins/agent/src/replicas.rs`: from the router's reports, an app answering four times slower with four waiting
  gets a second replica, and one answering as fast does not; what it learnt is kept with its count.
- `specs/features/replicas.feature`, "An app that answers slower as requests wait gets another replica before
  eight are in flight": the real router and agent, an app that answers one request at a time, ten requests one
  after another, then twenty six at a time: two replicas, where eight in flight a replica wanted one. Its app takes
  a quarter of a second an answer: in a full features run every answer is a quarter to half a second later than
  the app made it, which four waiting on a tenth of a second did not outweigh (it failed three runs in three).
