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
- **Not Weft's own UDP or a TCP read.** `__skb_wait_for_more_packets` is the kernel's wait in a blocking receive on a
  datagram socket: UDP, a Unix datagram or seqpacket socket, or netlink. A blocked TCP read waits elsewhere
  (`sk_wait_data`). Weft's name server and DNS clients use tokio's sockets, which wait in epoll, not in a receive. A
  blocking receive on netlink is what glibc makes inside a name lookup that asks which addresses the machine has
  (`getaddrinfo` with `AI_ADDRCONFIG`, `getifaddrs`), so a library resolving names on blocking threads is the next thing
  to rule out.

## Again, on 11 December 2026

A local gates run (the default concurrency, not 128) held its features test for 3,504 s in https.feature's "A custom
domain is served over HTTPS once the server has its certificate", in its step `"shop.example.com" answers over HTTPS`,
while every other scenario had ended. That step's client (`https_get` in `crates/features/src/steps/https.rs`) waited
with no limit for the TCP connection, the TLS handshake and the router closing the connection, so which of them never
came was not seen. Of eight runs of the features test beside four
busy loops, gdb ready at 360 s, none hung (seven failed on a step since fixed, replicas.feature's ten requests answered
one after another).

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

## If it hangs again

While it hangs, before killing it:

```sh
pid=$(pgrep -f 'debug/deps/weft_features' | head -1)
cat /proc/$pid/task/*/wchan | sort | uniq -c | sort -rn | head      # where the threads wait in the kernel
gdb -p $pid -batch -ex 'thread apply all bt' > /tmp/features-hang.txt 2>&1   # and in Weft: the frames above the wait
grep -A12 'recvmsg\|recvfrom\|recv ' /tmp/features-hang.txt | grep -E '^#[0-9]+ ' | awk '{$1=$2=""; print}' | sort | uniq -c | sort -rn | head -20
```

The frames above `recvmsg` or `recvfrom` name the library and the step. Then write the cause here, with the test that
fails for it.
