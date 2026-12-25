# 195. Refusals and secret reads in the dashboard's activity log

The Team page's Activity tab reads each entry as a sentence. A request the API refused reads as what was asked, with a
red "refused" badge in place of "not done" and the refusal's words below it; a read of a project's variables' values or
a server's install script reads as one ("read shop's production variables"). With a control plane serving the dashboard
and an agent token for shop's previews refused a rollback, sign in and open Team, then Activity.

Last run 13 December 2026: see below.

## Last run

- Date: 2026-12-13
- Flow: The dashboard's activity log marks refusals and says who read a secret (decision 0190): this build's control plane, in memory on 127.0.0.1:4795, serving this tree's `web/dashboard/out`, signing in through the GitHub stand-in (`tools/e2e/github.mjs`). The operator added octocat, made shop and an agent token for its previews; with it, `weft rollback shop` and `weft env set shop API_URL ...` twice, each exit 4; the operator set the variable, ran `weft env pull shop --environment production`, connected a server (203.0.113.7) and read its install script. `weft activity` had the rollback and one env.set refused (the second within the minute not written), the pull and the install script's read. The Team page's Activity tab, octocat signed in, at 1280 and 390 px, listed in 144 and 113 ms: "the operator's token read srv_…'s install script", "... read shop's production variables", "agent token claude (tok_…) of the operator set API_URL on shop" and "... rolled shop back", each with a red "refused" badge and the refusal's words below it, and nothing scrolled sideways at either width
- Result: Pass
