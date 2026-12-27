# `FactoryClaims.tla`

## What it models

One issue or pull request that several of the factory's agents claim and move at once, all as one GitHub account
(`tools/factory/claim.py`): askers reading the item and the "eyes" reaction, removing a claim that ran out, putting on
their own and reading the item again, any of them gone after any step; one that was told the wrong account; movers
putting on a "rocket" as their lock, reading the item again, taking the old state label off, then the lock, and putting
a new label on; the item put back into the old state

## What was checked

**Yes**, every CI run that touches a spec: every state of `FactoryClaimsMC` (70,155 of them: three askers, one mover),
`FactoryClaimsAccountMC` (158,987: two askers, one told the wrong account, one mover, put back once) and
`FactoryClaimsMovesMC` (5,573: three movers, put back once), with liveness. Ten naive versions must break: any answer to
the reaction taken for a yes, whatever claim is there removed, the item not read again, claims that never run out, whose
reaction it was not looked at, no lock but what GitHub says of the old label, whatever lock is there removed, the item
not read again once locked, a lock that ends when the label is put on again, and the new label on before the old is off

## What `FactoryClaims` claims

- `OneMine`: of all agents told `mine`, at most one holds a claim that has not run out. A claim runs out after an hour, or
  when the label is put on again.
- `MistakenHasNone`: an agent that was told another account than the one GitHub knows it as is never told `mine`. It
  would not see that claim, so it would never run out.
- `MineInState`: nobody is told `mine` of an item that had left the state by then.
- `OneState`: an item never has two state labels, so of two that move it from one label only one adds its own.
- `ReasonIsActedOn`: a mover that writes down why the fixer gets it has the item to move, so no reason is of a move that
  another made.
- `ClaimedAgain`: the item of a claimer that is gone is claimed again, while it stays in its state and somebody asks
  who was told the right account.

`FactoryClaimsMC.must-fail-deaf.cfg` takes "there already" for a yes, and two get the item.
`FactoryClaimsMC.must-fail-any.cfg` removes whatever claim is there: two read the same stale one, the first removes it and
claims, and the second removes that new claim and claims too. `FactoryClaimsMC.must-fail-once.cfg` does not read the item
again: it was moved on in between, and its next agent finds it held. `FactoryClaimsMC.must-fail-forever.cfg` lets no claim
run out. `FactoryClaimsAccountMC.must-fail-trusting.cfg` does not look whose reaction GitHub says it made.
`FactoryClaimsMovesMC.must-fail-answer.cfg` has no lock and goes by GitHub's answer: two are told that they took the old
label off, and both add theirs. `FactoryClaimsMovesMC.must-fail-any.cfg` removes whatever lock is there, and
`FactoryClaimsMovesMC.must-fail-unread.cfg` does not read the item again once it has the lock.
`FactoryClaimsMovesMC.must-fail-unread-reason.cfg` is that one too: it writes down why for a move that is another's.
`FactoryClaimsMovesMC.must-fail-again.cfg` ends a lock when the label is put on again, as a claim: its mover is still at
work. `FactoryClaimsMovesMC.must-fail-first.cfg` adds the new label before the old one is off.

Taken from GitHub and tried on it on 23 December 2026, not shown: it answers "created" to one of several reactions at once
(eight at once, eight times). It does not answer "not found" to all but one that take a label off: up to six of six were
told yes, which is why a move has a lock. Taken as given: a mover's calls with the lock end within ten minutes. Not
promised: a mover that is gone after it took the old label off leaves the item with no state label, which its answer names
if it can still give one.
