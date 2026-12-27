# `ServerOffline.tla`

## What it models

A server going offline and coming back, told to its team once each (decisions 0074 and 0177;
`crates/ports/src/tells.rs`, both stores, `crates/application/src/offline.rs`): control planes looking at the server
with no lock between them while its agent goes quiet, goes for a minute and calls again, and failing it over when its
router does not answer either, each failover whose move took telling the team it went offline then

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServerOfflineMC` (232,108 of them: two planes, the agent
calling again up to three times, its router answering or not, a write of the store's failing), deadlock checking on.
Five naive versions must break: a change made before its entry is written, a plane that writes what it decided from its
own read, a store that takes the plane's read of the last call, a server judged back by the minute alone, and a failover
that tells nothing

## What `ServerOffline` claims

- `OnceEach`: the team is never told the same thing twice in a row: offline, then back, then offline, whatever the
  number of control planes looking or failing it over.
- `NeverWrong`: the team is never told a server went offline while its agent was calling (a failover's entry, while
  nothing had failed over), nor that it is back before its agent called again.
- `ToldInTheEnd`: once the agent keeps calling, or stays gone, what the team was last told is what is so.
- `FailureTold`: a server whose apps a failover started elsewhere is told offline, however soon its agent calls again.
- `LogSaysSo`: what the store holds the team was told, the activity log tells them, though the store fails a write.

The store makes each change as one compare-and-set on the server's `offline_since`: a look's offline judged against
its agent's last call as the store holds it then, a back judged against a call since `offline_since`, and a failover's
offline, asked only by a control plane whose move took, judged by what the team was last told alone, `offline_since`
the last call the failure was judged by. The entry is written with the change, in one step (decisions 0074 and 0177):
`ServerOfflineMC.must-fail-split.cfg` makes the change first, as Weft did until 21 December 2026, and a store that fails
before the entry leaves an outage nobody is ever told of (`changes_nothing_when_the_word_cannot_be_written` in the
store's contract, which fails with the two in the old order). One gap is left: a failover whose own telling fails, for
a server that calls again within its minute, is not told (the entries of its apps' moves are); no step of the model's
"correct" mode fails there.
`ServerOfflineMC.must-fail-unlocked.cfg` has each plane write what it decided from its own read: two planes tell the
team the server went offline. `ServerOfflineMC.must-fail-stale.cfg` has the store check what the team was told but
take the plane's word, read before, for the last call: an agent that called in between is told offline. The first is
a test in the Postgres adapter (`twenty_control_planes_looking_at_once_tell_the_team_once_each_way`), which fails with
the condition taken out; the second is a case of the store's contract (`tells_a_team_once_its_server_goes_offline`:
a server whose agent called after the cutoff is not told offline). `ServerOfflineMC.must-fail-minute.cfg` judges back
by the minute alone: a server its failover told offline at half a minute reads back at the next look, its agent still
quiet. `ServerOfflineMC.must-fail-untold.cfg` has a failover tell nothing: flow 176 (`docs/e2e.md`) found a server
failed over and calling again within the minute that was never told offline. The first is a case of the store's
contract (`never_tells_a_team_its_server_is_back_before_it_calls_again`), which fails with `came_back`'s check of a
call since taken out; the second is the scenario "A failed server back within a minute is told offline, then back" in
`specs/features/failover.feature`, and the application's `tells_a_server_back_within_the_minute_back_once_it_calls`,
which fail with the failover's tell taken out.
