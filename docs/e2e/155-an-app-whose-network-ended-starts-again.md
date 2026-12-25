# 155. An app whose network ended starts again

pasta joins each app's network to the server's, and the holder it starts keeps its sockets, the app's port on the
server among them (decision 0166). With pasta gone the app reads as exited and starts again. On `up.sh`'s stack, with a
request to front through the router every 0.1 s:

```sh
ss -ltnpH 'sport = :<front port>'      # pasta and sleep, each holding the port
kill -KILL <pasta>                     # the holder left, as a crash of pasta leaves it
```

Read what each request answered, `upstreams.json`'s port for front, and `weft logs front`: front started again on
another port, the old one let go, and every request but one already on its way answered 200.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: An app whose network ended starts again (decision 0166): on `up.sh`'s stack on this build, front (in a runc container whose network pasta joins to the server's, on 127.0.0.1:28198, held by pasta 22334 and its holder `sleep`) asked through the router every 0.1 s; pasta alone killed with KILL at 11:42:07.750, its holder left, as a crash leaves them. The request sent 23 ms later waited 0.90 s and was answered 502; the next, 1 s after the kill, was held 0.21 s and answered 200 from front started again on 29921 (`> node server.js` at 11:42:08 in `weft logs front`), 28198 let go; every one of the 212 requests after the kill but that first answered 200. Before this build the port went on taking connections nothing answered and front read as running
- Result: Pass
