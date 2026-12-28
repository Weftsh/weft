# 190. Production's key rotated from the dashboard

The project's Settings tab says on its last line what `weft app-key show` says, and rotates the key as `weft app-key
rotate` does, once the project's name is typed (decision 0187). A control plane on Postgres serving the dashboard, the
GitHub stand-in for sign-in, one server as for 189 and shop's app, deployed, with octocat a member:

```sh
node ui.cjs signin; node ui.cjs shot before  # "Production key · Never rotated. Production holds the key now in use."
kill -STOP <agent>                         # so the deploy that follows waits
node ui.cjs rotate                         # typed "shop", Rotate shop: "Rotated shop's production key: ..."
curl -H 'Host: shop.weft.localhost' :18990/queue  # weft-bare-host: own control plane (#1554); 401 "shop's production key (WEFT_TOKEN) was rotated ..."
kill -CONT <agent>                         # the new deploy serves with a new key; /queue 200
node ui.cjs shot after                     # "Rotated by octocat 5 seconds ago. Production holds the key now in use."
weft app-key show shop --json; weft activity            # 2 rotations by octocat; app_key.rotate, twice
```

Last run 12 December 2026: see below.

## Last run

- Date: 12 December 2026
- Flow: Production's key rotated from the dashboard (decision 0187): this build's control plane on Postgres (127.0.0.1:4796, a database of its own) serving the dashboard built from this tree, GitHub's sign-in answered by `tools/e2e/github.mjs`, one server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18990) keep their data on a tmpfs, and shop from acme/shop, the app of 189, deployed by the operator, with octocat a member. Signed in as octocat in Chrome, the Settings tab's last line, at 1280 and 390 px with nothing scrolling sideways, said "Production key · Never rotated. Production holds the key now in use." with a Rotate button, drawn as every confirm's is. Rotate opened "Rotate shop's production key?", which said the key shop's production app was given as `WEFT_TOKEN` is refused at once and production deployed again, its "Rotate shop" shut until `shop` was typed and marked for a person with those words; typed and rotated (answered in 109 to 133 ms), the line said "Rotated by octocat just now. Production holds a key rotated since, which is refused ..." under "Rotated shop's production key: the old key is refused from now on. Deploying production again (`main` at `23d7681`) so its app is given the new key. Jobs already queued are still delivered." This app builds in no time: the first rotation's deploy served before the next request reached the app. So for the second the agent was stopped (SIGSTOP) first: the app's `/queue` was refused 401, "shop's production key (WEFT_TOKEN) was rotated, so this one is refused: production's app is given the new one as it is deployed again", while `/` still showed the key before; the agent let go, the new deploy served 218 ms later with a new key and `/queue` was answered 200. Read again, the line said "Rotated by octocat 5 seconds ago. Production holds the key now in use." at both widths; `weft app-key show shop --json` said 2 rotations, by octocat, production holding it; `weft activity` listed both, "octocat: app_key.rotate". The branch and commit, drawn as code inside brackets, read badly and are on the Deployments tab: the notice now says "Deploying production again so its app is given the new key.", as the Variables tab's does, which a third rotation, with the dashboard built again, showed.
