# 203. Apps spread over three servers at the limit, and deploys that do not wait

A team whose cloud account runs all the servers its limit allows, two of them full and one empty (decision 0246), and what a
deploy waits for there (decisions 0094 and 0247). `tools/e2e/spread.sh` starts from nothing, on `up.sh`'s stack without
srv_a:

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
sudo env "PATH=$PATH" tools/e2e/spread.sh evens     # steps 1 to 6, about forty minutes
sudo env "PATH=$PATH" tools/e2e/spread.sh labels    # step 7, about thirteen
sudo env "PATH=$PATH" tools/e2e/spread.sh deploys   # steps 4 to 6 alone, about three, the third server being empty
sudo env "PATH=$PATH" WEFT_E2E_PROFILE=v0.1.11 tools/e2e/spread.sh deploys   # the same of a release, unpacked in target/v0.1.11
```

It needs root, Postgres and port 80, wipes `$WEFT_E2E` first, prints each command and what came back, says `ok` or `WRONG` of
each thing that must hold, and exits 1 if one did not. `KEEP=1` leaves it all up, `tools/e2e/spread.sh down` stops it.
Nothing of Weft's is shortened: the walk waits the five minutes between two moves, and no app has to move twice, so the 24
hours an app rests never come into it.

- **The servers** are made with `weft servers create hetzner` in the stand-in, connected with `--max-servers 3`, and each
  boots with the id and the key it was made with: this build's agent and router at 127.0.0.1, .2 and .3
  (`WEFT_E2E_CLOUD_NET=127.0.0`), the router on port 80, 2048 MB each, which is four productions. Their apps and builds are
  plain processes (`WEFT_RUNTIME=processes`).
- **The bucket** is moto's, on :5056, as in flow 81.
- **The apps** are Node servers whose build says when it began and takes as long as the step wants: a minute for the long one.
  Seconds after `weft deploy` are counted to that line in the build's log, so they hold for any release.
- **The visitors** ask each app every second to the end (`tools/e2e/ask.py`): the first ones from when all of them are live,
  which is before the third server is made, a new one from when it is. They ask over HTTP, where Weft's DNS says the app is,
  looked up again once that answer has run out. Over HTTPS a move is not walked here (#610).

What each step shows, and what came back:

| Step | What came back |
| --- | --- |
| 1. A third server, empty, beside two with four productions each (2048/2048 MB); then `weft clouds scaling hetzner on` | cedar went from server 2 to server 3 within 25 seconds, and maple from server 1 five minutes later: 1536, 1536 and 1024 MB of 2048, no two servers 30 points apart. At no look was more than one move under way. `weft activity` had both, "autoscaler: moving cedar's production from srv_... to srv_...", "srv_... has 100% of its memory set aside and srv_... 0%: moving an app evens them out", and for maple 25% |
| 2. Every app asked every second, through steps 1 to 6 | 18,507 requests: 2,282 for each of the eight apps, 126 for oak and 125 for pine, the two that came in step 4. All 18,507 were answered 200 by the app's own page. The slowest took 9.5 s, to maple, and 9.3 s, to cedar: each held while its app changed servers. No other app had one over 30 ms |
| 3. Autoscaling on for half an hour more | Nothing moved, and `weft activity` had no other move |
| 4. `weft deploy oak` and `weft deploy pine` at the same moment, each build taking 20 s | oak was built and started on server 3, pine on server 2 |
| 5. `weft deploy birch` on server 1, a build of 60 s, and then `weft deploy elm`, which runs there too | elm's log: "built ahead on srv_... and kept in the team's bucket, for the server that runs it", server 2, and once birch was live, on server 1, "took the build from the team's bucket: nothing was cloned or built". Both answered v2, and both still ran on server 1 |
| 6. `weft storage disconnect`, and step 5 again | `weft deployments list elm`: "waiting for a server: srv_... is building birch, and this build is next in line. With a bucket connected (`weft storage connect`), srv_... could build it now". It was built on server 1 when birch's was done |
| 7. As step 1, the empty server labelled `preview` before autoscaling is on | Nothing moved in twelve minutes, over twice the wait between two moves, and `weft activity` had no move. All 5,808 requests to the eight apps were answered |

How long after `weft deploy` a build began, against v0.1.11, which has none of #320, #322 and #324:

| | This tree | v0.1.11 |
| --- | --- | --- |
| Step 4, from `deploys`: two servers with three apps each and one with none | 0.6 s and 0.6 s, on two servers | 0.5 s and 21.3 s: both on the empty server, one after the other |
| Step 4, from `evens`: three, three and two apps | 0.6 s and 0.6 s, on two servers | 0.5 s and 0.5 s, on two servers too, with eight apps deployed onto three servers: it does not even servers out itself |
| Step 5 | 0.5 s, on another server | 60.7 s, on its own once the long build was done |
| Step 6, no bucket | 60.3 s | 59.5 s |

On v0.1.11 `deploys` says `WRONG` three times, as it must: "they start on two servers", "it was built meanwhile" and
"server 1 built nothing of it".

Last run 24 December 2026: see below.

## Last run

- Date: 2026-12-24
- Flow: Apps spread over three servers at the limit, and deploys that do not wait (decisions 0246, 0094 and 0247): `tools/e2e/spread.sh`, main at e8d24a8f on Postgres, three servers in the Hetzner stand-in with `--max-servers 3`, each a real agent and router, moto's bucket. Two servers with four productions each and one with none: autoscaling moved two apps, five minutes apart, to 1536, 1536 and 1024 MB of 2048, and then nothing in half an hour. Two new apps deployed at once: both builds began after 0.6 s, on two servers. An app whose server was at a build of a minute: built on another server after 0.5 s and put live by its own; without a bucket after 60.3 s, once the long build was done. All 18,507 requests, one a second for each app, answered 200. The empty server labelled `preview`: nothing moved in twelve minutes. v0.1.11: both new apps on one server, the second's build after 21.3 s, and the app behind the long build after 60.7 s
- Result: Pass
