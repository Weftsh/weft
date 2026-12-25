# 179. A slow client holds no connection open

A client that sends its request slowly, or never finishes it, is closed once it stops keeping up: 10 s for a TLS
connection's first bytes, 10 s more for its handshake, 30 s for each request's head on either listener, and 30 s for a
connection left idle between requests. A router with a data folder routing sl.weft.test to a static build, a
certificate for it kept in `certs/sl.weft.test.json`, and a stand-in for the agent's socket:

```sh
WEFT_DATA_DIR=/tmp/wsl WEFT_ROUTER_LISTEN=127.0.0.1:18180 WEFT_ROUTER_TLS_LISTEN=127.0.0.1:18443 weft-router &
python3 -I slow.py 18180 18443 sl.weft.test 60
# plain_silent: closed after 30.0 s           (before: still open after 60 s)
# plain_head_never_ends: closed after 30.0 s  (a header byte a second)
# https_silent: closed after 10.0 s           (before as well)
# https_hello_never_ends: closed after 10.0 s (the first 20 bytes of a ClientHello)
# https_handshake_never_ends: closed after 10.0 s
# https_head_never_ends: handshake in 0.0 s, closed after 30.0
# plain_idle_after_answer, https_idle_after_answer: answered, then idle: closed after 30.0
# plain_slow_but_whole: answered HTTP/1.1 308 Permanent Redirect after 5.7 s; https_asks_normally: 200 <h1>Slow</h1>
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A slow client holds no connection open (slowloris): this build's router and one from before it, each with a data folder routing sl.weft.test to a static build, a certificate for that name in its `certs` folder, and a stand-in for the agent's socket, on 127.0.0.1:18180 (HTTP) and 18443 (HTTPS), against ten clients at once, each given up after 60 s. The router before held open a plain connection that said nothing, one sending a request head a byte a second that never ended, a TLS connection that sent the first 20 bytes of its ClientHello, one that sent its whole ClientHello and never its last message, a head dripped over TLS, and a connection kept alive and idle after its answer on either listener: all still open at 60 s. Only a TLS connection that said nothing was closed, at 10.0 s. This build closed them at 30.0 s (plain, said nothing), 30.0 s (head never ended), 10.0 s (TLS, said nothing), 10.0 s (half a ClientHello), 10.0 s (handshake never ended), 30.0 s (head over TLS) and 30.0 s (idle after its answer, on each listener). Both answered a head sent a byte every 100 ms that ended within 6 s (308, to HTTPS), a request over TLS (200 `<h1>Slow</h1>`) and curl.
- Result: Pass
