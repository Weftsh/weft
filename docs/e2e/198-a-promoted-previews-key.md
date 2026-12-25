# 198. A promoted preview's key

On `up.sh`'s stack, with acme/shop deployed to production and as a preview (decision 0248):

```sh
weft promote shop <the preview>            # "building feature/login again as production's, ..."
weft jobs enqueue shop --path /api/job; weft logs shop    # "... with its own key"
weft app-key show shop                     # "Production holds the key now in use."
weft app-key rotate shop                   # deploys feature/login again, not main
weft promote shop <a folder's preview>     # refused: "... no commit to build again as production's ..."
```

Last run 23 December 2026: see below.

## Last run

- Date: 2026-12-23
- Flow: A promoted preview built again as production's (decision 0248): `tools/e2e/promoted.sh` (every request answered 200 through a promote, a rollback, a promote whose build srv_a refused and one asked again, 356 of 356, and 404 once shop was private), then `up.sh`'s stack with Postgres and acme/shop. `weft promote shop <the preview>`: "building feature/login again as production's"; once live, production's GREETING, and a queued job "with its own key", where it was "another key" before. The app's own enqueue 200 with production's key, 403 with the preview's. `weft app-key rotate shop` deployed feature/login again: the old key 401, the new 200, the next job "with its own key"; after `weft rollback shop`, "holds a key rotated since". The preview kept its own address. One deployed from a folder was refused, with what to do. Production pointed at the preview itself in the database, as before: `weft app-key show` said it holds no current key, and promoting it again ended that. The Deployments tab at 1280 and 375 px, nothing sideways. Apps as plain processes
- Result: Pass
