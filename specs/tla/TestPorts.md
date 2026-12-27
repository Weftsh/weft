# `TestPorts.tla`

## What it models

The ports that copies of one test pick when they run at the same time on one machine (`tools/lib/e2e-up_test.py`, held
to it by its `test_copies_that_begin_at_the_same_number_never_have_a_port_in_common` and
`test_no_port_is_picked_while_another_test_may_be_starting_a_program`): each copy going through the blocks of numbers
once from any of them, binding a block's mark, binding each port of it and letting it go; then its tests side by side,
using a port and letting go of it again, and starting programs that have the copy's sockets for a moment; or ending at
any moment

## What was checked

**Yes**, every CI run that touches a spec: every state of `TestPortsMC` (19,256 of them: two copies, three ports each,
and just the blocks for them), with every copy getting its ports. Four naive versions must break: picking a port with no
mark, letting go of the mark once a port was looked at, blocks that begin at any number, and picking ports while the
tests start programs

## What `TestPorts` claims

- `NeverShared`: no port is picked by two copies that run at the same time, also when both begin at the same block.
- `NeverRefused`: what a copy tests finds each port it was given free: of the other copy, its marks and its looks, and of the
  programs its own tests start.
- `NobodyRunsOut`: with just enough blocks for both, neither runs out of them.
- `PicksAll`: a copy that is not ended first has all its ports in the end.

A port is let go of before the program it is for binds it, so the pick alone keeps nobody away. The first number of a block
is its mark, which stays bound until the copy ends; the system lets go of it however that happens. One mark for a block, as a
socket kept for each port came near the 256 files a Mac allows a program.
`TestPortsMC.must-fail-unmarked.cfg` is the test until #1091, whose copies took each other's ports.
`TestPortsMC.must-fail-early.cfg` lets go of the mark with the first port, and is no better.
`TestPortsMC.must-fail-anywhere.cfg` lets a block begin at any number: two copies then have a mark each, and a port in common.
`TestPortsMC.must-fail-together.cfg` picks ports while other tests start programs: one that does not run yet still has the
port that was looked at, and it is refused.

Not modelled: other programs, which take none of these numbers unless a person has them do so; what a killed copy started and
left running, which may hold a port of its for a moment more; and a port that a test itself listens on, which a program
started meanwhile has too, as no test binds a port again after letting go of it.
