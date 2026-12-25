# 81. Builds on a build server, handed over in the team's bucket

A control plane on :4790 with data in memory and `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, moto on :5057 with a bucket
`bs-weft` (flow 24), and two real agents with their routers, started under `umask 022` with their data in `/tmp`:
srv_app (2048 MB, router on 127.0.0.1:8091) and srv_build (2048 MB, 127.0.0.2:8091). Two repositories in a local git
folder (`WEFT_GIT_BASE=file://...`): acme/shop, a Procfile app (`web: python3 server.py`) that answers its version,
with a Dockerfile beside the Procfile and a `feature` branch; and acme/broken, whose `buildCommand` exits 1.

```sh
AWS_SECRET_ACCESS_KEY=x $W storage connect --endpoint http://127.0.0.1:5057 --region us-east-1 --bucket bs-weft --access-key-id x
$W servers label srv_app prod,preview; $W servers label srv_build build
$W projects create shop --repo acme/shop && $W deploy shop
$W projects create broken --repo acme/broken && $W deploy broken
$W deploy shop --branch feature
# srv_build's agent stopped, a new commit pushed to main
$W deploy shop
```

shop's deploy was ready a second after it was made, and srv_app's router answered `shop v1 at /` (srv_build's: 404).
`weft logs shop` said "built ahead on srv_build and kept in the team's bucket, for the server that runs it", then "took
the build from the team's bucket: nothing was cloned or built". The deployment listed the build server's warning,
"Dockerfile: (whole file): present, but Procfile takes precedence, so it is not used". The bucket held the build
(`weft/images/<project>/<revision>.tar.gz`) and what production's builds keep (`weft/cache/<project>/production.tar.gz`);
srv_build kept only the build's log, srv_app the build and its variables. broken's deploy failed with
"built on srv_build: `echo failing on purpose >&2; exit 1` exited with 1:" and its output, and srv_app built nothing of it
(`weft deployments list` showed only the last line, so it now names the build server too: "built on srv_b: ...").
The `feature` preview was built ahead the same way, taken by srv_app from the bucket, and smoke-tested there: "smoke
test: GET / answered 200 in 3 ms" (no screenshot: Chrome does not draw in this sandbox, see "Known fixes"). With
srv_build's agent stopped, the next deploy of main waited until srv_build counted as offline (33 s), then srv_app built
it itself ("kept this build in the team's bucket, for any server that lacks it") and served `shop v2 at /`; `weft servers
list` showed srv_build offline. Last run 6 December 2026.

Run again on 23 December 2026 with a control plane on Postgres and an app whose build takes 20 seconds, for what the queue
hands out while a build server holds a prebuild. srv_build relabelled `prod` part way through: srv_app was given nothing
until the prebuild was done, then took the build from the bucket. srv_build killed part way through: srv_app was given the
deploy once the lease had run out and srv_build counted as offline (44 s), and built it; srv_build back again was given
nothing, and the prebuild was closed.

Run on 23 December 2026 with two kinds of processor, on `up.sh`'s stack with moto: srv_a as the app's server and srv_build,
real agents on x86_64, and srv_arm played with `curl` as an agent that says `"arch": "aarch64"` and builds for others.
With srv_arm the only one labelled `build`, srv_a built shop's deploy itself, and srv_arm, asking all the while, was given
nothing. With srv_build beside it, srv_build built the next one ahead and srv_arm was given nothing again. Once srv_arm
said `riscv64`, or no kind, as an agent of a release before, it was given the build, as before. Then the autoscaler, with
the Hetzner stand-in: the server Weft made (x86_64) ran shop, and the only other with room was aarch64: "autoscaler: kept
srv_…: shop's production fits on no other server (srv_own has room, but another kind of processor than srv_…)". When that one
said x86_64, the next look drained the server and booked shop onto it.

Run on 23 December 2026 with nothing labelled by hand, on `up.sh`'s stack with moto: srv_a runs quick and slow, srv_b beside
it has nothing to do. slow's `release:` command takes 25 seconds. slow was deployed again, and quick 3 seconds later.
Before an idle server built for a busy one, quick's build began 22.4 s after its deploy, on srv_a, once slow's was over. With
it, 0.1 s after its deploy, on srv_b, its `release:` command there too; when srv_a was done with slow, `weft logs quick` said
"took the build from the team's bucket: nothing was cloned or built", and `weft servers list` showed both apps on srv_a
still. Then srv_b's agent was killed in the middle of a build of quick, with srv_a at work on slow: once srv_b's lease had run
out, srv_a built quick itself, and it went live.

## Last run

- Date: 2026-12-06
- Flow: Builds on a build server, handed over in the team's bucket: srv_app labelled prod,preview and srv_build build, a moto bucket; a deploy built on srv_build, kept in the bucket and served by srv_app, which built nothing, with the build server's warning on the deployment; a failing build failed the deploy naming srv_build; a preview built ahead and smoke-tested on srv_app; with srv_build's agent stopped, srv_app built the next deploy itself once srv_build counted as offline
- Result: Pass (decision 0094)
