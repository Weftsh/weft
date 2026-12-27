# 154. Requests held for apps a server is starting again

After a restart of the server, nothing listens where the agent before had its apps, and the router still holds those
ports (decision 0034). The agent leaves them out as its first step and sends what its runtime runs once it can ask; the
router holds a request for an app with no replica as it would for a wake. On `up.sh`'s stack, with a request to front
through the router every 0.1 s, stop the agent and everything a restart stops:

```sh
source tools/e2e/env.sh
kill -TERM <agent>; ss -ltnpH 'sport = :<front port>'   # pasta and the holder it starts: kill -KILL both
runc --root /tmp/weft-e2e/data-a/containers/state kill <front container> KILL
curl -s -H "Host: $(host front.weft.localhost)" http://127.0.0.1:8080/   # 502 while no agent runs
```

Start the agent with the environment it had (`/proc/<agent>/environ`), and read its first lines, `upstreams.json`'s
times and what each request answered: held, then 200, with none answered 502 after the agent's first step.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: The router holds requests for apps its server is starting again (decision 0034): on `up.sh`'s stack on this build, front (acme/front, in a runc container whose network pasta joins to the server's, on 127.0.0.1:20159) asked through the router every 0.1 s; its agent stopped with SIGTERM (11:34:05), then everything that held 20159 (pasta and the holder it starts, `sleep`) killed and front's container killed with `runc kill`, as a restart of the server leaves them: a connection to 20159 was refused, and the 9 requests sent while no agent ran answered 502 in about 1 ms from the ports the router still held. The agent started at 11:34:06.395 and said "1 of the 3 apps' addresses the router was sent answer nothing: it holds their requests"; `upstreams.json` was written 6 ms later without front, and again 0.63 s after the start, once the runtime listed what runs, with front on its new port (28198). Of the 125 requests from the start, the one sent 1 ms after it, before the agent's first step, answered 502; the next was held 1.02 s and answered 200 from the restarted front, and the other 123 answered 200 in under 6 ms. With the build before this one, which wrote only once the runtime was up, 5 requests in the agent's first half second answered 502. Flow 148's 502 at 09:47:33 was this. Found on the way: with pasta killed and its holder left, the port still took connections nothing answered (the holder shares pasta's listening socket), a request waited 1.7 s for a 502, and the agent's check read the port as answering
- Result: Pass
