# 178. A request reaching a kept connection as the app closes it is sent again

An app server closes a connection it kept open once it has been idle a while, and a request the router sends on it
then is sent again on a new connection when its method may be repeated and it has no body; nothing else is. The
router before this build and this one, each with a data folder routing ka.weft.test to an app on 127.0.0.1:18090 and
a stand-in for the agent's socket that answers the router's hello:

```sh
python3 closer.py 18090 &       # answers each connection's first request, closes it as the next one arrives
WEFT_DATA_DIR=/tmp/wka WEFT_ROUTER_LISTEN=127.0.0.1:18080 weft-router &
for _ in $(seq 200); do curl -s -o /dev/null -w '%{http_code}\n' -H 'Host: ka.weft.test' http://127.0.0.1:18080/; done | sort | uniq -c
# before: 100 200, 100 502; this build: 200 200
for _ in $(seq 20); do curl -s -o /dev/null -w '%{http_code}\n' -H 'Host: ka.weft.test' -d order=1 http://127.0.0.1:18080/; done | sort | uniq -c
# both: 10 200, 10 502: a POST is never sent twice
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A request reaching a kept connection as the app closes it is sent again: this build's router and the one before it (the same tree with the router sending each request once, as before), each in front of an app on 127.0.0.1:18090 that answers the first request on each connection and closes the connection as the next arrives, unanswered (what Node does to a request that meets its keep-alive timeout), with a stand-in for the agent's socket answering the router's hello. 200 GETs one after another to ka.weft.test, then 20 POSTs with a body: the router before answered 100 of the GETs 502 and 10 of the POSTs, each logged "connection closed before message completed"; this build answered all 200 GETs 200, and the same 10 POSTs 502, never sent twice (the app read each once). A Node app with a keep-alive timeout of 30 or 100 ms, visited by 16 threads at pauses near it beside eight busy loops, gave no 502 to either router in 4,800 requests each: the race needs a busier runtime than one router's, as the features run beside four busy loops had (build-output.feature's /members answered 502, "connection closed before message completed").
- Result: Pass
