# 92. jemalloc, and nothing blocking a request thread

The stack rebuilt from the commit that made jemalloc the allocator of the control plane, agent and router, and
moved the router's reads of its routing table and upstreams, its load report, and the control plane's hashing of an
upload off the threads that answer requests (decision 0103). `tools/e2e/down.sh; WEFT_E2E_MEMORY_MB=4096
tools/e2e/up.sh`, then:

```sh
grep -a -c _rjem_je_malloc target/debug/weft-{router,agent,control-plane}     # each links jemalloc
for i in $(seq 1 30); do r shop.weft.localhost /slow/$i -o /dev/null -w "%{http_code}\n" & done; wait
for i in $(seq 1 12); do r shop.weft.localhost /slow/x$i -o /dev/null & done; sleep 0.8
ss -tn state established | awk '{print $4}' | sort | uniq -c   # in flight, by replica port
```

Then a change to the shop pushed and `$W deploy shop` while a loop asked for shop.weft.localhost every 20 ms and kept
each answer's status and version, twice; a folder (a Procfile, `server.py`, `message.txt`, `public/` with a 4 MB file)
deployed as a new project with `$W deploy folderdemo --folder .` and no bucket; and flow 91 again, with the router
started by `WEFT_TRUSTED_PROXIES=127.0.0.1/32 tools/e2e/router.sh`.

All three binaries held jemalloc's symbols. The 30 slow requests were all answered 200, by four replicas; the 12 in
flight were three on each of the four ports. Through the second deploy, 415 answers, all 200: 152 from v2, then 263
from v3, with no gap between. The folder's deploy said "Uploaded to the control plane.", its build logged "unpacked the
folder uploaded for this deploy: 5 files", and folderdemo.weft.localhost answered with `message.txt` and `/ls` with
"Procfile message.txt public server.py". `load.json` was rewritten each second. Flow 91 read as it did on its own run:
403 to a request not from Cloudflare, 200 from 104.16.0.1 and 2606:4700::1, the block list applied to
`CF-Connecting-IP` on the custom domain alone, 200 again once off, and `orange` refused with exit 3.
Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: The servers on jemalloc, with nothing blocking a request thread (decision 0103): the stack rebuilt and restarted, all three binaries linking jemalloc; 30 slow requests to shop answered 200 by four replicas, then 12 in flight held three to each; shop deployed twice under a request every 20 ms, 415 answers through the second deploy, all 200 (152 from v2, then 263 from v3); a folder holding a 4 MB file deployed with no bucket and served; `load.json` rewritten every second; flow 91 run again and read the same
- Result: Pass (decision 0103)
