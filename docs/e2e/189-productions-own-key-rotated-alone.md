# 189. Production's own key rotated alone

Production's app key (`WEFT_TOKEN`) carries a generation from its first rotation (`wak2.`), and the control plane refuses
one older than its project's, so a leaked key is stopped alone: `weft app-key rotate` refuses the old key at once and
deploys production again so its app is given the new one; previews keep theirs, and a job already queued is delivered with
the key of the deploy that takes it (decision 0187). A control plane on Postgres, one server as for 187, and shop's app,
which queues a job with its own key at `/queue` and says which key each delivery carried:

```sh
weft app-key show shop                     # "... was never rotated. Production holds the key now in use."
curl -H 'Host: shop.weft.localhost' :18980/queue  # weft-bare-host: own control plane (#1554); 200; its delivery: "own key"
weft app-key rotate shop                   # "... the old key is refused from now on ... Deploying production again (...)"
curl -H "Authorization: Bearer <the old key>" -d '{"path":"/api/email"}' $CP/v1/projects/shop/jobs   # 401
curl -H 'Host: shop.weft.localhost' :18980/queue  # weft-bare-host: own control plane (#1554); the new deploy: 200, its delivery "own key"
weft jobs enqueue shop --path /api/queued-before --delay 20; weft app-key rotate shop   # delivered after, own key
weft rollback shop; weft app-key show shop # "Production holds a key rotated since, which is refused ..."; /queue 401
WEFT_TOKEN=<a previews token> weft app-key rotate shop  # exit 4; the app's own key on either route: 403
weft promote shop <the newest>; weft activity           # app_key.rotate, twice; MCP: get_app_key, rotate_app_key
```

Last run 12 December 2026: see below.

## Last run

- Date: 12 December 2026
- Flow: Production's own key rotated alone (decision 0187): this build's control plane on Postgres (127.0.0.1:4790, a database of its own), a server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18980) keep their data on a 256 MB tmpfs, and shop, a Procfile app from acme/shop that queues a job with its `WEFT_TOKEN` at `/queue` and writes down, for each delivery, whether it carried its own key (each key named by its kind and a digest's start, never itself). Deployed: the app's key `wak1`; `weft app-key show shop` said "shop's production key (WEFT_TOKEN) was never rotated. Production holds the key now in use."; `/queue` was answered 200 and its delivery carried the app's own key. `weft app-key rotate shop` (23 ms) said the old key is refused from now on and "Deploying production again (rev_99sr…, main at 23d7681…) so its app is given the new key"; that same moment the old key was refused on `jobs.enqueue`, 401 "shop's production key (WEFT_TOKEN) was rotated, so this one is refused: production's app is given the new one as it is deployed again", and so was the app's own `/queue`. 5 s later the new deploy served with a `wak2` key; `/queue` 200, its delivery with the app's own key, and `show` said "rotated by the operator's token 4s ago. Production holds the key now in use." A job queued with a 20 s delay, then a second rotation: the job was delivered after it, to the newest deploy, with that deploy's own key. `weft rollback shop` to the deploy given the first rotation's key: `show` said "Production holds a key rotated since, which is refused: its app queues no job and keeps no blob until production is deployed again", its `/queue` 401, and a job queued by the operator was still delivered to it with its own key. An agent token reaching shop's previews read the key's standing (exit 0) and was refused rotating it (exit 4, "this token reaches the previews of shop only ..."); the app's own current key was 403 on both routes ("an app's key (WEFT_TOKEN) may only queue background jobs and keep blobs for its own project"). A production token's `weft promote` back to the newest deploy: "Production holds the key now in use.", `/queue` 200. `weft activity` listed both `app_key.rotate`s, the rollback and the promote. `weft mcp` listed `get_app_key` and `rotate_app_key`, and each answered for shop, the rotation with its redeploy. The control plane restarted on the same database after a third rotation: the key before it still 401, the app's `/queue` 200, `app_key_rotations` one row and `app_key_given` four. `weft app-key rotate nothing` exited 5.
