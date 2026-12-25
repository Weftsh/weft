# 23. A private repository, through Weft's GitHub App

On a fresh stack (`tools/e2e/down.sh --wipe`, `repos.sh`, `up.sh`), whose GitHub stand-in plays the App
(`tools/e2e/github-app.mjs`, with a key `up.sh` made) and serves `$WEFT_E2E/git` over HTTP as GitHub does, which
is where srv_a clones from. `$W members add octocat`; `$W github repos` says the App reads none of the team's
repositories yet, with the stand-in's install address. `git clone http://127.0.0.1:4701/acme/shop.git` works:
nothing has made it private yet.

In a browser (or `curl` with a cookie jar, following each redirect), open
`http://127.0.0.1:4701/apps/weft-e2e/installations/create?account=acme&repositories=shop` and sign in at the
stand-in as `octocat`, an admin of acme there: the install page sends the browser to the Setup URL, which sends it
through sign-in with `installation=<id>`, a number the stand-in gives once, and it lands on the dashboard.
`$W github repos` lists `acme/shop  private`; an anonymous clone now answers "repository not found", and
`select * from github_installations` has `<id>|acme|organization|team_default`. `monalisa`, a member but no admin of
acme, doing the same lands on "The App was not connected": "Only an admin of acme can connect its installation of the
App", with a link on to Weft.

`$W projects create shop --repo acme/shop`, `site` from `acme/site`, deploy both: both go "Ready" and `r
shop.weft.localhost /` answers "shop v1". The stand-in serves a private repository only with a token the App was
given for it, so shop's clone carried one; `grep -r ghs_` over `$WEFT_E2E` (the agent's builds, every log)
finds nothing. Commit v2 to shop and deliver a signed push naming `installation: 99`, which no team linked:
`{"deployments":[]}`; the same push from acme's installation deploys, and shop answers "shop v2". An `installation`
event `deleted` answers `{"unlinked":true}`, `$W github repos` says it reads none again, and a deploy of shop
fails with "acme/shop at main was not found: check the branch, and that Weft's GitHub App reads it if it is
private (`weft github repos`)". With the dashboard built, install it again on acme for `shop site billing`, sign in
at `http://127.0.0.1:4700/` as octocat and open New project: the repository field offers `acme/billing`, `acme/shop`
and `acme/site` (each "private") as you type, and the line under it reads "The repositories Weft's GitHub App reads
are offered as you type. Install it on more", linking to the stand-in's install page; nothing scrolls sideways at
390 px. The first run's refusal page led nowhere and the failure only said "this server may
not read it"; both now say what to do. Last run 3 December 2026.

Uninstalled without Weft being told: `curl -X POST 'http://127.0.0.1:4701/_uninstall?account=acme'` has the stand-in
forget acme's installation and deliver nothing. Install it on acme again: `github_installations` has two rows for acme,
the older one dead, and shop still deploys, a project made from it has the repository's own default branch, and its pull
request gets its comment, each with the newer installation. Last run 25 December 2026.

As it starts, the control plane asks which events the App is subscribed to, and `grep "GitHub App is" $WEFT_E2E/cp.log`
has "the GitHub App is sent every event Weft acts on: push, pull_request". After `WEFT_E2E_APP_EVENTS=push up.sh` it has
"the GitHub App is not sent pull_request, which Weft acts on: turn it on under 'Permissions & events' in the App's
settings on GitHub". `up.sh` does not wait for the GitHub stand-in, so about every other start the line is the one below,
with "Connection refused": run `up.sh` again. With another key in `WEFT_GITHUB_APP_KEY`, or nothing listening at
`WEFT_GITHUB_API_URL`, it has "could not check which events the GitHub App is sent, and tries again in a day: ..." with the
reason, and `/healthz` answers 200; without the App's settings, no line. `curl http://127.0.0.1:4701/app`, not signed by
the App, answers 401. Last run 23 December 2026.

## Last run

- Date: 2026-12-03
- Flow: A private repository, through Weft's GitHub App: installed by an admin of the account through sign-in, linked to their team alone, refused for a member who is not an admin; builds clone with a token for that one repository that no log keeps; a push from an installation no team linked deploys nothing; uninstalled, a deploy says what to do; the dashboard offers the App's repositories as you type
- Result: Pass, after two fixes (a refusal page that led nowhere, a failure that did not say what to do)
