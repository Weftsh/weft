# `StackPorts.tla`

## What it models

How the test stack's start waits for its ports (the loop over `weft_e2e_held` in `tools/e2e/up.sh`), after it has asked what
runs of its own tree to end: each round reads the clock, asks whether the tree's programs still run, looks at the ports one
by one, and judges. Meanwhile the program lets go of its port, ends, or never does; a stand-in lets go within the grace, and
is not asked about; and another checkout's program keeps a port, or lets go of it. Any time may pass between two steps

## What was checked

**Yes**, every CI run that touches a spec: every state of `StackPortsMC` (3,680 of them: every mix of the three that may hold
a port, two steps of time for the grace and four for the limit), with every start decided. Two naive versions must break:
asking about the programs after the look at the ports, and reading the clock after it

## What `StackPorts` claims

- `NeverStartsHeld`: it never starts while a port is held.
- `NeverRefusesItsOwn`: what it refuses is a port that another holds, or one of its own program's that still ran when the
  limit was over. Never one that its own tree alone held and has let go of.
- `Decides`: it starts or refuses in the end, also where its program never ends.
- `RefusesAnothers`: a port that another checkout's program keeps is refused.

`StackPortsMC.must-fail.cfg` is `up.sh` until #1640: the program ended after the look that found its port held and before it
was asked about, with the grace over, and the free port was refused.
`StackPortsMC.must-fail-clock.cfg` asks about the programs first and reads the clock last: where one look takes the whole
grace, what it found is refused, though a stand-in had let go since.

`tools/lib/e2e-up_test.py` holds the script to it with a `node` that answers late
(`test_a_program_of_this_tree_that_ends_during_a_late_look_is_not_taken_for_anothers`,
`test_a_port_let_go_of_during_a_late_look_is_looked_at_again`).

Taken as given: a program that `pgrep` no longer finds holds no port, and a stand-in ends within the grace of being asked.
Not modelled: a program that takes a port anew, such as another checkout's start at the same moment.
