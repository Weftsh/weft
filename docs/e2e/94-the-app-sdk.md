# 94. The app SDK

With `up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` and a moto bucket `e2e-weft` on 127.0.0.1:5056
connected, a repository `acme/appsdk` holding the package as npm would be given it (`pnpm pack` in `web/app-sdk`,
13 files) in `vendor/`, a `package.json` that depends on it by `file:` with its lockfile, and a `server.mjs` that
imports `blobs`, `jobs`, `weft` and `WeftError` from `@weftsh/app` and answers `/keep`, `/read`, `/list`, `/remove`,
`/link` (opens a URL from `blobs.url` itself, so it is never printed), `/queue` and `/other` (another project's
blobs), printing each POST it is sent with what `jobs.isFromWeft` said:

```sh
$W projects create appsdk --repo acme/appsdk && $W deploy appsdk && ready appsdk   # `npm install`, then running
r appsdk.weft.localhost '/keep?path=notes/hello.txt&body=hello%20from%20%40weftsh%2Fapp'   # kept, 54 ms
r appsdk.weft.localhost '/read?path=notes/hello.txt'      # hello from @weftsh/app
r appsdk.weft.localhost '/list?prefix=reports/'           # reports/june.csv 3, reports/may.csv 5
r appsdk.weft.localhost '/queue?path=/api/email&payload=%7B%22to%22%3A%22ada%22%7D'   # waiting, then done
r appsdk.weft.localhost /api/email -X POST -H 'authorization: Bearer wak1.team_default.appsdk.production.Zm9yZ2Vk'   # 401
```

Each blob call answered through the router in 10 to 54 ms: kept, read back, `reports/june.csv 3, reports/may.csv 5`
under `reports/`, `200 hello from @weftsh/app` from the link the SDK made, removed, then `reports/june.csv 3` alone and
"no such file" for the one removed. `weft blobs list appsdk` listed the same two files, and boto3 found them at
`weft/blobs/prj_…/notes/hello.txt` (22 bytes, `text/plain`) and `.../reports/june.csv`. `/other` was refused: "WeftError
403 forbidden: an app's key (WEFT_TOKEN) is appsdk's: it may not act for another project". A job the app queued for
`/api/email` was done after one delivery ("answered 200 in 7 ms"), the app printing `job /api/email by Weft attempt 1
{"to":"ada"}`; one queued with a 5 s delay was delivered 5 s later. A POST with a made-up app key, and one with no
key, were answered 401 "not Weft's" and printed as refused. With the bucket disconnected, keeping and reading a file
threw "WeftError 409 conflict: blobs live in the team's own bucket, and none is connected: connect one with `weft storage
connect`"; reconnected, the file read back. No log of the stack, nor `weft logs appsdk`, held `X-Amz-Signature`,
`X-Amz-Credential` or `wak1.`. Under Bun 1.4.4, the package's own sources with the operator's token in `WEFT_TOKEN`
kept, read, listed, removed (`get` then answering `null`) and queued, and a climbing path was refused as a `WeftError`
400 `invalid_input`. Last run 7 December 2026; on 22 December 2026, with the package named `@weftsh/app`, all of it again
but the delayed job, the disconnected bucket and Bun.

## Last run

- Date: 2026-12-07
- Flow: The app SDK, `@weftsh/app` (decision 0105): an app installed from the package as `pnpm pack` makes it (its types built, its licence beside it), deployed with a moto bucket; a file kept, read back, listed under a prefix with its size, opened by a link the SDK made and removed, each through the router in 10 to 54 ms, the file in the bucket under the project's id with its content type; another project's blobs refused with the API's reason; a job the app queued, and one delayed 5 s, delivered "by Weft"; a POST with a made-up key and one with none answered 401 by `jobs.isFromWeft`; with the bucket disconnected, a `WeftError` naming `weft storage connect`; no log holding a signed URL or an app key; the same under Bun
- Result: Pass (decision 0105)
