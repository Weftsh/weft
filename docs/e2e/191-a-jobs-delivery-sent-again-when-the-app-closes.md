# 191. A job's delivery sent again when the app closes a kept connection

Deliveries are at least once (decision 0057). An app that closes a connection it kept open as a request arrives on it
(Node closes one idle for five seconds) used to cost a job's delivery one of its attempts, before the app saw it, and a
backoff. The router sends this server's own delivery again on a new connection, with its payload; a visitor's POST,
whatever headers it carries, never. A control plane on Postgres, one server's agent and router, and shop, an app that
answers each connection's first request and closes it as the next arrives:

```sh
curl -H 'Host: shop.weft.localhost' :18991/  # weft-bare-host: own control plane (#1554); 200 "connection 6 read 0 bytes": kept in the router's pool
weft jobs enqueue shop --path /api/email --payload '{"to":"ada"}' --attempts 2
weft jobs list shop      # "done, 1 of 2, answered 200" (the router before: "done, 2 of 2", 10 s later)
cat app.log   # connection 6: POST /api/email attempt 1, closed unanswered; connection 7: the same, answered 200
curl -X POST -H 'x-weft-job-id: bgj_forged' -d '{"to":"eve"}' -H 'Host: shop.weft.localhost' :18991/  # weft-bare-host: own control plane (#1554); 502, once
```

Last run 12 December 2026: see below.

## Last run

- Date: 12 December 2026
- Flow: A job's delivery that meets a kept connection closing (decision 0057): this build's control plane on Postgres (127.0.0.1:4798, a database of its own), a server connected as 127.0.0.1 whose agent (apps as plain processes) keeps its data on a tmpfs, its router on :18991, and shop from acme/shop, an app that answers the first request on each connection, keeps the connection and closes it, unanswered, as the next request arrives (what Node does at its keep-alive timeout), writing down every request with its connection. First under the router built from `main` before this change: a visitor's GET answered 200 (connection 3), then `weft jobs enqueue shop --path /api/email --payload '{"to":"ada"}' --attempts 2`: its first delivery reached connection 3, was closed unanswered and answered 502, the router logging "connection closed before message completed"; the second, on connection 4, was answered 200, and `weft jobs list` said "done, 2 of 2", 10.3 s after it was queued. Then this build's router in its place (stopped, started on the same port): a visitor's GET (connection 6), then the same job: its delivery reached connection 6, was closed unanswered, and was sent again on connection 7 with its 12 bytes, attempt 1, answered 200; "done, 1 of 2", 29 ms after it was queued, nothing in the router's log. Under both, a visitor's POST with `x-weft-job-id: bgj_forged` on a kept connection reached the app once and was answered 502 ("This app is not answering. It may be restarting: try again.").
- Result: Pass
