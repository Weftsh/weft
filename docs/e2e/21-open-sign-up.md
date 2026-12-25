# 21. Open sign-up

From a fresh stack open to sign-up: `tools/e2e/down.sh --wipe`, then `WEFT_OPEN_SIGN_UP=1 tools/e2e/up.sh` and
`tools/e2e/repos.sh`. In Chrome, sign in at `http://127.0.0.1:4700/` as `monalisa`, whom nobody added: the Projects
page says "No projects yet" (not that they are on no team), and the Team page lists them alone, "you". Make `mona-site`
from `acme/site`: `$W projects list` (the operator's, the first team) does not have it. On the Servers page connect
`127.0.0.1`, user `deploy`, port `2222`, and show its install script: its key is `wsa1.team_gh_monalisa.<id>.…`, and
`$W servers list` does not have the server. Start an agent as `<id>` with that key in its environment and a router
on :8081 (as flow 16 does): the row comes online, and a deploy of `mona-site` from their page is claimed and built by
that agent alone and goes "Ready"; `curl -H "Host: mona-site.weft.localhost" 127.0.0.1:8081` answers "site v1", and
the first team's router on :8080 answers 404 for it. `$W activity` lists nothing of theirs. Two tabs signing in as
`hubot2` at once leave one row for him in `members` (`team_gh_hubot2`). Her servers page has no sideways scroll at
390 px. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: Open sign-up: someone new signs in on a control plane open to sign-up, gets a team of their own, makes a project, connects a server of their own, and deploys to a live URL served by that server alone; the first team and theirs never see each other's projects, servers or activity; two tabs signing in at once make one team
- Result: Pass
