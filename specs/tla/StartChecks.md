# `StartChecks.tla`

## What it models

The container each runtime makes and removes as it starts, to be sure it can make any
(`crates/adapters/runc/src/check.rs`): runtimes with folders of their own whose containers' cgroups are made under one
parent, each killed at any step of its check and started again, while the `runc run` a killed one started goes on alone,
reading its bundle, entering its cgroup, readying its root and writing its state

## What was checked

**Yes**, every CI run that touches a spec: every state of `StartChecksMC` (14,400 of them: two runtimes, each killed
once) and of `StartChecksAgainMC` (12,987: one killed twice, beside another), with liveness, deadlock checking on. Five
broken versions must break: one name for every check, one for every check of a folder, clearing nothing away, clearing
away only what runc lists, and clearing away what runc knows before the bundles

## What `StartChecks` claims

- `NeverRefused`: no start is told that it can make no container because of a container of another's: another runtime's,
  or one that a killed start of its own left.
- `ClearedAway`: what a killed start left goes in the end, whatever it had come to: its bundle, what runc knows of it, its
  container and its cgroup.

`StartChecksMC.must-fail-fixed.cfg` has one name for every check, as it was until #876: runc refuses the second,
"container's cgroup is not empty". `StartChecksMC.must-fail-per-folder.cfg` has one for each runtime's folder, and a start
meets what its own killed one left running. `StartChecksMC.must-fail-unswept.cfg` clears nothing away.
`StartChecksMC.must-fail-by-list.cfg` clears away what runc lists, which has nothing of a container that is still being
made. `StartChecksMC.must-fail-state-first.cfg` clears away what runc knows before the bundles, and a `runc run` in between
the two still finds its bundle.

Taken from runc: it refuses a cgroup that holds a process, and one that cannot ready its root or write its state ends what
it made. Taken for given: `runc delete --force` looks for a state and removes its folder in one step. A state written
between the two would leave a check that ends by itself, and its empty cgroup, which no other start uses. Not modelled: a
server where no container can be made, whose check fails and says why.
