# The features test hung once at 128 scenarios at a time

Not solved: written down so the next hang is read rather than guessed at.

## What was seen

Once, on 7 December 2026, `cargo nextest run -p weft-features` with 128 scenarios at a time (cucumber's
`max_concurrent_scenarios`, set by hand) and nextest capturing output ran for more than 9 minutes at a load of 0.01.
About 266 of its threads were waiting in the kernel's `__skb_wait_for_more_packets`. Only the kernel's wait channel was
read, not the threads' own stacks. The code was the one before 0076d70 (a held claim ends on the control plane's clock
too), and five runs after that commit passed in 26 s.

## What it is not

- **Not reproduced.** On 9 December 2026: five runs of the code before 0076d70 (`a7897fd`, in a worktree with a
  target folder of its own) at 128 scenarios with capture took 74 to 76 s each. Three runs of `main` (`0589ab7`) at
  128 took 39 to 42 s.
- **Not a step blocking the runtime the in-process servers need.** Every scenario passed on a runtime of one worker
  thread (604 scenarios, 36 s). There a step that calls a server of the same runtime with a blocking client (`ureq`) in
  place of `spawn_blocking` would hang every time, since cucumber runs a plain step inline on a worker.
- **Not the threads that were seen waiting: those were the agents' socket listeners.** `__skb_wait_for_more_packets` is
  where the kernel parks a blocking receive on a datagram socket, and also a thread blocked in `accept` on a listening
  Unix stream socket: on 12 December 2026 a Python thread in `accept` on such a socket read exactly that in its
  `wchan`. Every agent a features run starts leaves one such thread behind, its socket's listener
  (`bins/agent/src/socket.rs`), blocked in `accept` for the life of the process by design (CLAUDE.md, "Known fixes",
  on `python3 server.py`). So the 266 threads were the listeners of about as many agents as the run had started by
  then, and say nothing of the hang. (This page first read them as a blocking DNS lookup on netlink, which was wrong.)
  gdb confirmed it on 12 December: 60 s into a healthy run, 62 of the test's 135 threads were in `accept4` under
  `weft_agent::socket::listen`, 57 were the blocking pool's idle threads and 4 the runtime's workers. What held the run
  was not among the threads read: a step waiting on a future that is never woken holds no thread of its own.

## Again, on 11 December 2026

A local gates run (the default concurrency, not 128) held its features test for 3,504 s in https.feature's "A custom
domain is served over HTTPS once the server has its certificate", in its step `"shop.example.com" answers over HTTPS`:
the run printed nothing after that step. Cucumber prints scenarios in the order they are written, as each ends, so a
scenario written after it may have been held too; that it alone was held was not shown. That step's client
(`https_get` in `crates/features/src/steps/https.rs`) waited with no limit for the TCP connection, the TLS handshake
and the router closing the connection, so which of them never came was not seen. Of eight runs of the features test
beside four busy loops, gdb ready at 360 s, none hung (seven failed on a step since fixed, replicas.feature's ten
requests answered one after another).

`https_get` now gives the whole request 60 s and then fails, naming how far it got (`no TCP connection`, `no TLS
handshake`, `sent no request` or `no whole answer`) and what it had read: the next time it fails rather than holding the
run, and says where to look. The router's side, in `bins/router/src/https.rs`: `edge::open` waited at most 10 s for the
first bytes, but neither the TLS acceptor (`LazyConfigAcceptor`, `into_stream`) nor hyper's connection set a limit of
its own, so a handshake or a request head that stopped half way was waited for as long as the client waited. Since
then (docs/e2e.md flow 179) the handshake is given 10 s after the first bytes and each request's head 30 s, and the
router closes the connection when either runs out; an answer the router is still making has no limit of its own.

A separate slowdown, not a hang, came from the harness itself the same day: its stand-in for the router's load report
wrote files on the runtime's worker threads, which a busy disk stalled for every scenario at once (CLAUDE.md, "Known
fixes"). It writes in `spawn_blocking` now.

## Under load, 12 December 2026

Two full runs at a time beside two busy loops and a disk writer syncing each block (a load of 31 to 67 on four
processors) found two failures and no hang. A run past all 683 scenarios failed its last check, a server's folder made
again by an agent slower to stop than its scenario waited (now waited for: `steps/late.rs`). Another failed
failover.feature's "keeps its apps": the control plane's look at a router still running had no answer within the 5 s
the steps gave it, half the control plane's own limit, which they give it now. Thirteen gdb samples of a run under that
load, 2 s apart, found the runtime's four workers parked in 3, busy in the rest (the control plane's handlers, the
agents' calls, builds starting), often on malloc's lock (`__lll_lock_wait_private` under `malloc` or `free`), the
sign of a lock holder the kernel took off its processor; none were held by a wait of the harness's own.

A third campaign, two runs at a time beside two busy loops, failed jobs.feature's retry ("the app was sent 1 at
/api/fail, not 2"): the job's first delivery met a kept connection Node closed as it arrived, the router answered it
502 and the attempt was spent before the app saw it, so the second was the last. The router sent again only a request
with no body; it now sends this server's own job delivery again with its payload (`bins/router/src/again.rs`).

With the three fixed (1f758ff), a fourth campaign ran 24 full runs the same way, two at a time beside two busy
loops and the disk writer: all 24 passed, each in 180 to 255 s, and no agent folder, `server.py` or `null-netns` mount
was left. The hang at concurrency 128 was not seen again in any campaign; each failure they found had a cause of its
own, a test that failed for it and a fix. Should it come back, the next section is how to read it.

## If it hangs again

Since 11 December a hang in `https_get` fails its step after 60 s, naming how far it got: read that line first. Anywhere
else, while it hangs and before killing it:

```sh
pid=$(pgrep -f 'weft_features-.*every_user_promise' | head -1)   # built under target/debug/build/, not deps/
for t in /proc/$pid/task/*; do cat $t/wchan; echo; done | sort | uniq -c | sort -rn | head   # kernel waits
gdb -p $pid -batch -ex 'thread apply all bt' > /tmp/features-hang.txt 2>&1   # and in Weft: the frames above the wait
```

Pass over the threads in `accept4` under `weft_agent::socket::listen` (one per agent the run started), the blocking
pool's idle threads (named `tokio-rt-worker` too, waiting on a condition variable in `blocking::pool` with no Weft
frame) and the runtime's workers parked under `park`. The workers are the LWPs `$pid + 2` to `$pid + 5`: threads they
start are named `tokio-rt-worker` too, LWP numbers wrap round in a long run, and a backtrace cut at 40 frames can lose
a worker's `multi_thread::worker::run`. A thread in any other wait names, in the frames above it, the
library and the step; if there is none, the run waits on a future nobody wakes, and the step that never ended is the
place to read. Then write the cause here, with the test that fails for it.

## One way that client was never answered, on 24 December 2026

`get` in `https.rs` wrote its request and never flushed. `tokio-rustls` answers a write as done while some of it still
waits in the TLS session, when the socket could not take it at once, and its documentation asks for a flush. The router
then hears no request and closes the connection after its thirty seconds, which is what a run of `moves.feature` saw
once in about 25. `get` flushes now. It fits the held step above, which had no limit then, but was not shown to be its
cause.
