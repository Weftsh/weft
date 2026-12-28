# 68. Advanced, closed until it is wanted

The dashboard stack of flow 67, with the dashboard built from this tree, and acme/shop, whose `main` and `feature`
branches are a Next.js app. Signed in as octocat, New project asked for a Name and a GitHub repository and nothing
else; under them, closed, "Advanced: the repository's default branch deploys to production, built from its root",
and the Production branch field could not be seen. Opened, it showed Root directory and Production branch, side by
side at 1280 px and one under the other at 390 px. The project `shopfront` made from acme/shop with `feature` typed
as its production branch went to its page at once, and its first build was ready on `feature`, marked Production:

```sh
weft --json projects list     # shopfront: repo acme/shop, production_branch feature
weft deployments list shopfront   # one ready revision on feature, production, "runs: Next.js's server"
curl -H 'Host: shopfront.weft.localhost' http://127.0.0.1:8090/  # weft-bare-host: own router, no env.sh host (#1554); the app's page
```

Deploy a branch then asked for the Branch alone, with "Advanced: the branch's latest commit" holding Commit. At a
phone's width its Deploy button first came above Commit; it comes after it now, in the page's order as well as on
screen. Each other form was opened at 390 px and looked at: connecting a server keeps User and Port under "as root,
on SSH's port 22", a bucket its Prefix under "Weft keeps everything under `weft/` in the bucket", a cloud account its
limit under "Weft runs at most 3 servers there", an agent's token its Days under "it stops in 30 days", and an import
from Vercel its team and Weft name. A share link's Days, under "it lasts 7 days", is held by its browser scenario.
Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Advanced, closed until it is wanted: New project asking for a name and a repository alone, its root directory and production branch under a closed Advanced, side by side at 1280 px and stacked at 390 px; a project made with `feature` as its production branch built there; Deploy a branch with its commit under Advanced; every other form looked at on a phone
- Result: Pass, after a fix (Deploy came before Commit on a phone)
