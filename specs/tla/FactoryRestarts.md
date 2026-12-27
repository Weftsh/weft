# `FactoryRestarts.tla`

## What it models

One pull request whose label should start its next agent, while starts are lost or late (decision 0255;
`tools/factory/restart.py`, `tools/factory/claim.py`): each time the label is put on one start goes out, which arrives
within 45 minutes, any time later or never, and then claims, or is not answered and gives its claim back; the script on
GitHub putting the label on again after an hour without a claim, stopped after any step and run again; the coordinator
doing the same once after 45 minutes, under another account, so that GitHub lets both hold a lock; an agent moving the
item on

## What was checked

**Yes**, every CI run that touches a spec: every state of `FactoryRestartsMC` (182,505 of them: two starts that slip,
the script stopped once), with liveness. Eight naive versions must break: no scheduled run, a label left off by a run
that was stopped, a lock that only its own account sees, no second look once it has the lock, a claim without a look at
the locks, a claim without a look at when the label was put on, a claim left there by an agent that GitHub did not
answer, and a label put back whoever took it off

## What `FactoryRestarts` claims

- `StartedInTheEnd`: whatever starts slip and wherever the script is stopped, an agent has the pull request in the end.
- `OneAtWork`: never two agents that claim are at work on the commit, also when a late one claims while the label is being
  put on again.
- `OncePerLostStart`: a label is only taken off to be put on again when it was on for 45 minutes, so the script and the
  coordinator never both do it for one lost start.
- `NotPutBack`: what an agent took off stays off.

`FactoryRestartsMC.must-fail-never.cfg` has no scheduled run, and nobody makes up for the second lost start.
`FactoryRestartsMC.must-fail-forgets.cfg` leaves a label off that a stopped run took off.
`FactoryRestartsMC.must-fail-alone.cfg` looks for no lock but its own account's, and script and coordinator both go on.
`FactoryRestartsMC.must-fail-unread.cfg` does not read label and claim again once it has the lock.
`FactoryRestartsMC.must-fail-blind.cfg` claims without a look at the locks, and
`FactoryRestartsMC.must-fail-late.cfg` without a look at when the label was put on: either way the label is put on again after
the claim was made, which ends it, and the next agent claims too. `FactoryRestartsMC.must-fail-keeps.cfg` leaves the claim
of an agent that GitHub did not answer, which the script takes for one at work. `FactoryRestartsMC.must-fail-any.cfg` puts
back a label whoever took it off.

Taken as given: GitHub runs the script again in the end, one run at a time, and ends a run after five minutes; the
coordinator asks for the label within ten minutes of its look, and its calls with the lock end within ten more; not every
start slips. Not modelled: an agent that claimed and then ended without moving the item or taking its claim back, and one
still at work after the hour a claim lasts, both the coordinator's to see; the reviewer beside QA, which claims nothing;
and a label put on or taken off by hand, without the lock.
