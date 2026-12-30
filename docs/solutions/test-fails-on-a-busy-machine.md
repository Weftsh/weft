# A test fails only on a busy machine, and load here does not make it fail

**What you see.** A test with a real Postgres fails once in CI ("pool timed out while waiting for an open connection",
#794) and passes here beside 60 busy loops, or beside the crate's other tests.

**Why.** Linux runs a program that has just woken before those that are always busy, so loops hardly slow one that mostly
waits. What a crowded runner takes away is processor time itself.

**How to see it.** Give the test and its Postgres a small part of one core, as root where cgroup v1 is there:

```sh
g=/sys/fs/cgroup/cpu/slow; mkdir $g; echo 8000 > $g/cpu.cfs_quota_us   # 8% of a core
for p in $postmaster $(pgrep -P $postmaster); do echo $p > $g/cgroup.procs; done
(echo $BASHPID > $g/cgroup.procs; exec <the built test program> --exact <test>)
```

Start at 40% and halve it. Several can run beside each other, each with a Postgres of its own.

**What fixed it.** The test gave a call half a second to get a connection, where production gives ten. A limit that only
says "this hangs" costs nothing while nothing hangs, so leave it as long as production's. Then put the fault back that the
test was written for, and see that it still fails.

## A shell script "timed out after 60 seconds", and stands nowhere

**What you see.** `subprocess.TimeoutExpired` from a script's test in CI, once in 150 runs (#1406), and 0 in 761 here.

**Why.** It was not stuck. A program started on a crowded runner takes 40 ms to 1 s, and `stack.sh` started one for every
process of the machine at every look (`readlink "/proc/$pid/cwd"`), then ten `pkill`s one after another, each of which goes
through all of `/proc`. Every call of that test took 45 s there, and the slowest passed 60.

**How to see it.** The load was CI's own: all script tests of `tools/` at once, on CI's Ubuntu (`Image:` at the top of a
job's log), unpacked from its `ubuntu-base` archive and entered with `unshare --mount --pid --fork` and `chroot`. Then let the
script say where its time goes, as its second line: `exec 8>>/tmp/trace; BASH_XTRACEFD=8; PS4='+$EPOCHREALTIME $LINENO '; set -x`.

**What fixed it.** One program for all processes: `find <pid>/cwd... -maxdepth 0 -printf '%h %l\n'`, one `pkill` with
`(one|other)`.

## "requests stopped being answered", and every one was

**What you see.** A step that waits for twenty more answers fails in CI, once in 60 failed runs (#1957), and 0 in some
hundred here: alone, 48 at once, under `kill -STOP`, in whole runs side by side.

**Why.** Nothing hung. The twenty come one after another and shared one minute. In whole runs side by side a request went
from 20 ms to 2-5 s for as long as the processors were taken, and twenty of them took 40 s.

**How to see it.** Take the processor away only from the step on, as the part before it hides the rest: start the test in
a group as above with no quota (`-1`), and when its log prints the step before, `echo 1000 > $g/cpu.cfs_quota_us` with a
`cpu.cfs_period_us` of 200000. Never judge by a run that `gdb` or `kill -STOP` held: it fails with the same words.

**What fixed it.** Each answer has the minute from the one before it (`answers_go_on` in `crates/features/src/steps/traffic.rs`),
and the step says how long the request that waits has waited, and at which server. Its words are now "went by without one
more of them", as only the answers it waits for need have stopped (#1976).

Five waits for several servers or their tables had one minute for all of them too ("srv_2 did not call in again", #1998). They
go through `all_come` in `crates/features/src/steps/comes_to.rs` now, which gives each thing its minute from the one
before it, and the pack's rule `one-deadline-for-several-waits` refuses the loops they were.

## "before the move: ... AccessDenied": the order was still under way

**What you see.** `moves.feature` fails in CI at "requests ... keep arriving over HTTPS at the edge address" (#1993): the
server refuses the handshake for the custom domain, as a router does that has no certificate for a name.

**Why.** The authority takes three seconds of the scenario's clock over an order, and the step itself has them pass, one
at each look. Cucumber polls every scenario from one task, so a busy machine makes a look and the pause after it take
20 to 50 s, and all looks shared one minute. The order was going on in every one of them.

**How to see it.** The group with a quota, as above, from the line ``I ran `weft domains add` `` on: 1000 of 700000 fails with
CI's words after four looks, 2000 of 200000 passes in six seconds after as many. A count of the looks tells the two
apart: a certificate that never comes has hundreds.

**What fixed it.** The limit is for how long nothing goes on, and an order that gets its second goes on (`Waits` in
`crates/features/src/steps/moves_https.rs`). Only that type has time pass for an order, so no step can do it under a
limit for all of its looks. When it fails now it says how many orders were under way.

## "nothing more in 60 s", and the machine had stood still

**What you see.** A scenario fails in CI at a wait that took no time in any other run: "had no whole answer: nothing more in
60 s; read so far: """ (#2354). Nothing about it is slow, and a small part of one core does not make it fail.

**Why.** The whole machine stood still for a minute, and its clock went on. When it ran again the limit was over before the
thing waited for had run at all.

**How to see it.** Stop the process for longer than the limit, at a few moments one after another (9, 10, 11, 12 s), as only
the wait that is under way then can fail:

```sh
cargo nextest run -p weft-features --no-run    # then find the program it built
cd crates/features && WEFT_FEATURE=moves.feature <program> run::every_user_promise_in_specs_features_holds --exact --nocapture & p=$!
sleep 10; kill -STOP $p; sleep 62; kill -CONT $p; wait $p
```

**What fixed it.** `Limit` in `crates/testkit/src/time_that_ran.rs` counts the time that ran: a thread notes ten times a
second that the process runs, and what is above a second between two notes is left out. The pack's rules
`step-limit-counts-a-halt` and `test-limit-counts-a-halt` refuse the clock itself in a step and in the tests of `bins` and
`crates`. The product's own limits still count a halt, and are right to:
a router that says "This app is starting" after 30 s can still fail such a run.
