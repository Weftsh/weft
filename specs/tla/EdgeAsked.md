# `EdgeAsked.tla`

## What it models

The address a provider makes for a team's edge, from the moment it is asked for (decision 0086): the answer lost, the
address made after the call was given up, a refusal to route it or to take it back, a store whose answer was lost and a
control plane that stops at any step, beside the edge's own pass and another account being connected in this one's place

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeAskedMC` (24: three things going wrong), with liveness.
Five naive versions must break: one that keeps nothing before it asks, one that takes a lost answer for no address, one
whose pass does not wait for edge mode to be turned on, one whose pass does not read the edge, and one that leaves the
account without reading it

## What `EdgeAsked` claims

- `NoneLeftBilled`: every address the provider made is in the end held by an edge, given back, or one the team was told
  of as its account was left, whatever went wrong. `EdgeAskedMC.must-fail-unrecorded.cfg` keeps nothing before it asks,
  and `EdgeAskedMC.must-fail-hasty.cfg` takes a lost answer for an address never made while the call may still make it.
- `HeldByItsEdge`: the address of an edge that is on is never given back. `EdgeAskedMC.must-fail-unlocked.cfg` looks while
  edge mode is being turned on, and `EdgeAskedMC.must-fail-blind.cfg` gives back what was asked for without reading
  whether an edge was recorded with it, as `EdgeAskedMC.must-fail-leaving.cfg` does when another account is connected in
  this one's place.

One address is asked for: a second attempt asks for one of its own, by another name. A provider that takes no address
back for ever, or whose token ran out, is not in the model: the team is told instead.
