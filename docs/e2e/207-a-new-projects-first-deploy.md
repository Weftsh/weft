# 207. A new project's first deploy, on a server whose resolver does not know the name yet

A name Weft has published is asked a certificate for by the control plane's word, not by what the machine's own resolver
remembers (decision 0210). The platform domain must be one a public authority issues for, and one nobody has made on the
internet. `WEFT_ACME_ROOT` must not be set (so no `WEFT_E2E_ACME=1`): with it the router asks for any name, and the walk
proves nothing. The ACME directory `tools/e2e/router.sh` gives the router with `WEFT_E2E_HTTPS=1` is one nothing answers
at, so its log says each time it asked.

```sh
WEFT_E2E_HTTPS=1 WEFT_PLATFORM_DOMAIN=apps.example.com WEFT_PREVIEWS_DOMAIN=preview.apps.example.com \
  bash tools/factory/stack.sh up && . tools/e2e/env.sh
stamp() { tail -n0 -F "$1" | while IFS= read -r line; do echo "$(date -u +%T) $line"; done; }     # the logs hold no times
stamp $E/cp.log & stamp $E/router-a.log &
$W projects create site --repo acme/site; getent hosts <its name>       # nothing: this machine knows no such name
$W deploy site
$W servers diagnose srv_a
```

Within half a minute of "a name is published domain=site-<scope>.apps.example.com" in the control plane's log, the
router's says "the certificate authority is unavailable: client error (Connect); trying again in a minute" of that host,
and never "waiting for DNS to resolve". Diagnose says `refused` of it, with the same words.

Last run 24 December 2026: see below.

## Last run

- Date: 2026-12-24
- Flow: A new project's first deploy, on a server whose resolver does not know the name yet (decision 0210): the e2e stack on Postgres with `WEFT_PLATFORM_DOMAIN=apps.example.com`, HTTPS on, an ACME directory nothing answers at and no `WEFT_ACME_ROOT`. The control plane's log said `a name is published` for site's production and preview names at 16:56:20, and the router's said at 16:56:30 that the authority could not be reached and that it tries again in a minute; `weft servers diagnose srv_a` calls such a name `refused`. On main at 90945bc2 the same walk said "waiting for DNS to resolve before asking the authority", and an hour to go
- Result: Pass
