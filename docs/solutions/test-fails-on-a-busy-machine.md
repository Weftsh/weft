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
