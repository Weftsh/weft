# `AgentRelease.tla`

## What it models

Which release the agents' rollout is of (decision 0069; `crates/application/src/agent_updates.rs`): control planes that
name one each, in any order and at once, as when one replaces another or is started again, each reading the one record
and then putting its own release's rollout there or going on with the one it finds, by compare-and-set; the kill switch
pressed on any of them at any moment

## What was checked

**Yes**, every CI run that touches a spec: every state of `AgentReleaseMC` (4,168 of them: three control planes, two
naming one release and one the release before it). Leaving the record as it is when no server has to move to the release
named, and putting a control plane's own release back whatever took its place, must each break

## What `AgentRelease` claims

- `NamedLastWins`: the release rolled out is the one named last, whichever control plane hears a claim after that. A
  control plane names its release with the first claim it hears, and again once it is started again.
- `NamedAgainStartsAfresh`: a release named again after another starts afresh, halted before or not.
- `HaltStands`: a halted release runs again only if a control plane named it, after another release, since the halt. One
  that named it before and is still there does not start it, nor does one that is started while it is halted.

What it does not claim: anything of the servers, which are `AgentUpdate`'s.

`AgentReleaseMC.must-fail.cfg` leaves the record as it is when no server has to move to the release named, as the control
plane did before 22 December 2026: naming the release before and then the halted one finds it halted still.
`AgentReleaseMC.must-fail-stays.cfg` has a control plane put its own release back whatever took its place: beside a new
one that names the release before, it undoes the kill switch.
