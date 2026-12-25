# 50. Function time limits

The stack's agent on the new build (and restarted with `WEFT_MEMORY_MB=16384`, as srv_a's 2 GB was taken by the
projects earlier flows left). `acme/slowfn`, a repository made for the run whose build writes `.vercel/output` with five
Node functions: `render` (every other path), `api/stuck` (never answers), `api/slow` (answers after 2 s, its own
`.vc-config.json` giving it 3), `api/streams` (writes a chunk and never ends) and `api/late` (answers after 2 s), the last
two given 1 s by their own `.vc-config.json`. Its vercel.json gives `api/stuck.js` 1 s, and 5 s to `lib/*.go`.

```sh
$W projects create slowfn --repo acme/slowfn && $W deploy slowfn; ready slowfn
cat <the build>/.weft/function-limits.json
for p in / /api/slow /api/stuck /api/streams /api/late; do r slowfn.weft.localhost $p -w ' [%{http_code}]'; done
r slowfn.weft.localhost /after; $W logs slowfn
```

The deployment was ready with one warning, "vercel.json: functions.lib/*.go: names none of this build's functions". The
limits beside the host read `{"api/slow":3,"api/stuck":1}` on the first build. Through the router: `/` answered at once;
`/api/slow` "slow but in time" after 2.0 s; `/api/stuck` 504 "The function ran past its 1s time limit." after 1.0 s;
`/api/streams` "first chunk" then cut off at 1.0 s (curl exit 18); `/api/late` 504 at 1.0 s, and `/after`, asked once it had
ended, still answered. `weft logs slowfn` said "function api/stuck ran past its 1s time limit (maxDuration)", and the same
of `api/streams` and `api/late`. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Function time limits: a build output whose functions are held to vercel.json's `maxDuration` or their own `.vc-config.json`'s, through srv_a's router: one that never answers given 504 at 1 s, one in time at 2 s of its 3, one streaming cut off at 1 s, one past its limit that ends later leaving the host answering; the project's logs naming each; a pattern that names no function warned about on the deploy
- Result: Pass (decision 0067)
