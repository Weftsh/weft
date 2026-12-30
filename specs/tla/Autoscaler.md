# `Autoscaler.tla`

## What it models

The server pool (`crates/domain/src/autoscale.rs`): two control-plane instances each deciding (scale out, drain,
undrain, destroy, relieve a busy server by moving one of its apps to another active server, decision 0093, or move an
app from a full server to an emptier one to even them out, decision 0246) from what they read and applying later, while
the scheduler places waiting apps and moves apps off draining servers, new servers boot, and a move that evens out is
switched or cancelled. Thresholds and load are abstracted: any proposal the policy's guards allow. Each server takes
some kinds of app, and a person may change which at any time (decision 0024). An app deployed from a folder in a team
with no bucket has its only build on its server, and a deploy may make any placed app one, or one no more
(decision 0071). A marketplace service may come to an active server and be deleted at any time, and never moves; a person
may drain the server it is on

## What was checked

**Yes**, every CI run that touches a spec: every state of `AutoscalerMC` (53,964 of them: three server ids against a
limit of two, two apps of one kind, two instances) and of `AutoscalerKindsMC` (17,760: a production and previews, either
from a folder at times, one instance), with every waiting app placed while a server takes it; and of `AutoscalerEvenMC`
(14,800: a settled pool of two unequal servers, two apps, one from a folder at times, two instances), with evening out
coming to an end; and of `AutoscalerServicesMC` (10,304: two servers, either with a service at times and drained by a
person at times, one app, two instances), with the waiting app placed. Nine naive versions must break: applying
decisions without the re-check (past the limit), re-checking all but a relief (its app lands on a server destroyed
meanwhile), re-checking all but a relief's label (its app lands on a server that takes its kind no more), re-checking
all but whether a server has an app's only build (that server is drained), re-checking a drain but for services and a
destroy but for services (a server with one is drained, or destroyed), evening out whenever the other server is
emptier (an app goes back and forth for ever), booking such a move without looking again (the emptiest server becomes
the fullest), and choosing a cancelled app again at once (no other ever moves)

## What `Autoscaler` claims

The claims are in `AutoscalerClaims.tla`, beside the steps.

- `NeverOverMax`: never more servers than the account's max, booting and draining ones included.
- `AppsOnLiveServers`: never destroys a server that still hosts an app.
- `AlwaysAnActiveServer`: scaling in never leaves the pool with nowhere to put an app.
- `DestroyOnlyEmptyDraining`: a scale-in and a scale-out never act on the same server at once; a server is
  destroyed only while draining and empty, so an undrain or a move that reached it first wins.
- `MovesLandWhereTaken`: no move, a relief's, a drain's or one that evens servers out, goes to a server that does not take
  its app's kind as it is booked, whoever changes the labels meanwhile. An app already there stays.
- `OnlyBuildsStay`, `NoDrainOfOnlyBuilds`: an app with its only build on the server it runs on is never moved, nor is a move
  booked for it, and the autoscaler never drains that server, whenever the app became one (decision 0071).
- `ServicesOnLiveServers`, `NoDrainOfServices`: a service is never on a server that is gone, and the autoscaler never drains
  a server that has one. A person may, and the autoscaler then neither destroys it nor stops at it.
- `WaitingAppsArePlaced`: every app waiting for a server gets one, unless no active server takes its kind.
- `EvensOntoActive`, `EvensWithinRoom`, `EvensNeverTooFar`: a move that evens servers out (decision 0246) is never booked
  to a server that is not active, over a server's room, or where its target would be fuller than the server the app leaves.
- `EvensStop`: once the pool has settled, evening out comes to an end: from some point on no app changes server.
- `EvensOut`: and it gets there. An app whose moves are cancelled every time does not keep the others from moving.

The last two have a premise, which `SettledSpec` states: from some point on no app comes or goes, no relief is decided, and
no server is added, drained, put back or destroyed. Without it a drain and an undrain that repeat for ever would move apps for
ever, under any rule. Evening out itself goes on under it, and so may a person's changes of the labels.
`AutoscalerEvenMC` checks the two from every state such a pool can be in: any app on either server or on none, a move booked,
decisions made and not yet applied, apps resting. `AutoscalerMC` checks what never happens in the whole pool, where two
instances do all the rest at once. They are two models because the endings are too slow to check over the whole
pool; the rule and its steps are the same definitions in `Autoscaler.tla`. In `AutoscalerMC` no app rests, which only allows more
moves: what never happens there never happens with the 24 hours either. No app comes from a folder there: the two claims about
those are `AutoscalerKindsMC`'s, and `OnlyBuildsStay` is `AutoscalerEvenMC`'s too, since over the whole pool with two instances
they take three times as long and the decision they are about is one instance's.

How far the model goes: an app is of size one and a server has room for two or three, so one app is always at least 30 points.
Decision 0246 shows for any sizes that the moves end. Room is weighed for these moves alone. A move that evens out is
booked and later switched, and once booked it goes on, as any move does, also when its target begins to drain or its labels
change; the target is not destroyed meanwhile. That an app which rests 24 hours is not back before the others had
their turn is taken as given, as fairness: a turn that comes round again and again is taken in the end.

Without the apply-time re-check (`still_valid` in code, `Valid` in the model) every one of the first four safety
claims breaks: two instances scale out past the limit together, or a destroy decided while a server was empty
lands after it was put back to work. `AutoscalerMC.must-fail.cfg` keeps that version. The re-check must be a
compare-and-set in the store (one transaction that reads the pool, checks, and writes), not a read followed
by a separate write. For scaling out it is `CloudStore::reserve` (decision 0025), which people creating
servers by hand go through too; for draining, undraining, placing and destroying it is `ServerStore::stand`,
`place` and `retire`, which share one lock (decision 0025). A relief (decision 0093) is a move booked with
`MoveStore::book`, under the same lock, only onto a server that stands active and is labelled for the app; a change of
labels (`ServerStore::label`) takes that lock too. `Moves` models the move's own steps.
`AutoscalerMC.must-fail-relieve.cfg` re-checks everything but the relief, and its app lands on a server another
instance drained and destroyed after the relief was decided. `AutoscalerMC.must-fail-label.cfg` re-checks everything
but the relief's label, and its app lands on a server that a person said takes its kind no more.
`AutoscalerMC.must-fail-only.cfg` re-checks everything but whether an app has its only build on the server, and drains it
after a deploy from a folder. The code asks right before it books or drains (`BuildsKept`). A deploy that gets in after that
is the model's `Deploy` of an app whose move is booked: the target cannot get the build, and the move is cancelled.

`AutoscalerServicesMC` has the marketplace services. The other models have none (`Served` is empty), and so the states they
had without them. `AutoscalerServicesMC.must-fail-drain.cfg` re-checks a drain but for services: one came to the server after
the look. So `ServerStore::stand` looks for services in the step that begins the autoscaler's drain, under the pool's lock,
which a new service takes too. `AutoscalerServicesMC.must-fail-destroy.cfg` re-checks a destroy but for services: after it was
decided the server was put back to work, got a service, and a person drained it. `ServerStore::retire` refuses that
(`ServiceRuns`). A person's drain is in this model for that alone: without it no draining server ever has a service.

For evening out, `AutoscalerMC.must-fail-even.cfg` moves an app whenever the other server is emptier: a server's only app
goes to the empty one and, a day later, back, for ever. `AutoscalerMC.must-fail-even-unchecked.cfg` books a decision without
looking again: two instances each move an app, and the emptiest server becomes the fullest. So the booking asks the rule again
under the pool's lock, in `MoveStore::book_even`. `AutoscalerMC.must-fail-even-again.cfg` does not let an app rest whose move was
cancelled: it comes first again at once, and no other ever moves.

Every model the PRD lists is written: lifecycle, alias swap, auth session, agent update and autoscaler, plus
the job lease the agent protocol needed, the background jobs apps queue, the cron firing the agents do, the placement agents race for, and
open sign-up. Each gets a row
here in the commit that adds it.
