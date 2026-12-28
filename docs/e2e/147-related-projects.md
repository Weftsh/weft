# 147. Related projects

A project's `vercel.json` names up to three of its team's projects in `relatedProjects`, by name, Weft id or the id an
imported project had on Vercel, and its build and app are given `VERCEL_RELATED_PROJECTS` as Vercel gives it (decision
0167): each one's production address, and the same branch's preview where one is ready. A private project has no
public address, so it is left out.

acme/relweb (`/tmp/weft-e2e/work/relweb`, made by hand for this run) depends on `@vercel/related-projects` 1.1.1; its
`build.js` writes what `withRelatedProject({ projectName: "front" })` says, and its `server.js` answers with what it says
then and now, and the variable itself. Its `feature` and `other` branches are its `main`.

```sh
source tools/e2e/env.sh
$W projects create relweb --repo acme/relweb && $W deploy relweb && ready relweb   # warns of prj_nowhere
r relweb.weft.localhost /                       # front at https://front.weft.localhost, at build and run time
$W deploy relweb --branch feature && ready relweb   # front has a preview of feature
curl -H "Host: $(host feature--relweb.preview.weft.localhost)" -H "x-weft-protection-bypass: $T" 127.0.0.1:8080/
                                                # front at https://feature--front.preview.weft.localhost
$W deploy relweb --branch other && ...          # front has none: the app's default, "preview":{}
$W access private front on && $W deploy relweb && ready relweb && r relweb.weft.localhost /   # []
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel storefront   # keeps prj_storefront
# vercel.json: ["front", "prj_storefront"], committed and deployed
r relweb.weft.localhost /                       # storefront at https://www.storefront.example
```

`$T` is a token from `weft bypass create relweb`. Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: Related projects (decision 0167): acme/relweb, whose vercel.json names `front` and `prj_nowhere` and whose build and server ask `@vercel/related-projects` 1.1.1 (installed by its build from npm) where `front` is; its production deploy warned "names prj_nowhere, which is no other public project of this team", and the package answered `https://front.weft.localhost` at build and run time; its preview of `feature` answered front's preview of `feature`, `https://feature--front.preview.weft.localhost` (front's preview frozen); a preview of `other`, of which front has none, the app's own default (`"preview":{}`); with front private, the deploy warned again and the variable was `[]`; `weft import vercel storefront` kept `prj_storefront` (Postgres's `imported_from`), and relweb's vercel.json naming `prj_storefront` gave the package `https://www.storefront.example`, the imported custom domain, as storefront's production
- Result: Pass
