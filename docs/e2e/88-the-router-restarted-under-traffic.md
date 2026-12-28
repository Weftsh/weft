# 88. The router restarted under traffic

The stack of flow 87 on this tree, shop6 with its certificate from `tools/e2e/cert.sh`. systemd stops the router with
SIGTERM on every restart, and so does `tools/e2e/router.sh` (`pkill`).

```sh
source tools/e2e/env.sh
H=$(host shop6.weft.localhost)       # the address its certificate is for
for i in 1 2 3 4 5; do curl -sk --connect-to $H:443:127.0.0.1:8443 https://$H/slow & done
sleep 0.5; kill -TERM $(pgrep -x weft-router)   # then wait for its /proc/<pid>/stat to read Z
python3 traffic.py 270 50,125,190    # a request every 0.2 s, counted by the minute; tools/e2e/router.sh at those seconds
weft metrics shop6 --minutes 6       # and the router's own: the link of `--full --json`, and data-a/metrics/<project>/
```

`/slow` answers after two seconds. The router before this change, sent SIGTERM half a second in, cut all five (curl's
`000` after 0.5 s). This one logged "weft router stopping: answering what is in flight", answered all five 200 after
2.0 s and exited (its state `Z`) as the last went; with nothing in flight it exited 18 ms after the signal, its drain
and last report taking 1 ms. Nothing answered on :8443 once it had gone, until the next started.

Under traffic, the router restarted at 01:40:09, 01:41:24 and 01:42:29 (each restart refusing two or three requests while
no router listened): the script had answers for 173, 251, 251, 256 and 210 requests from 01:39 to 01:43, and
`weft metrics shop6` read 173, 252, 252, 257 and 211, the uptime check's one a minute beside them from 01:40. The router's own
link answered the same minutes, 173, 252, 252, 257 and 211, read from the server's files: each minute with a restart
holds two lines, one from each router, marked by it (01:40: 39 and 213). Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: The router restarted under traffic: SIGTERM with five two-second requests in flight, each answered; a script sending shop6 a request every 0.2 s while only the router restarts three times, the control plane's minutes and the router's own kept minutes both equal to what was answered
- Result: Pass, after two fixes: a restarted router's minutes lost in the control plane (flow 87), and SIGTERM cutting every request in flight
