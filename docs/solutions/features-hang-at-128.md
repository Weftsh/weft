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
