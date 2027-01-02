# 2578: The X pixel a project asks for is put into its pages by its build

Date: 2027-01-02. Status: accepted.

## Question

A project that runs X ads wants X's pixel on its pages. Today the only way is to commit the snippet to
the site's own repository, as the GetterPack site carries PostHog. The console has no snippet or head
injection, and the router never rewrites a body — its proxy passes answers through untouched, by
design. How does a project get it without an ad vendor's code in source? And weft.sh, the site that asked first, is not a console project — it is `web/site` here, built
by `.github/workflows/deploy-build.yml` — so an agent-only feature never reaches it.

## What X gives

From X's help, "Conversion tracking for websites": the base snippet is a `twq` loader for
`https://static.ads-twitter.com/uwt.js`, then `twq('config','<ID>')`, before `</head>`, on every page.
It gives X its site-visit events; conversions are `twq('event', ...)` calls of the site's own,
after it. The ID is a public name, printed in every page by design — not a credential.
A strict CSP refuses it: X's help names the hosts a policy must allow, `static.ads-twitter.com`,
`ads-twitter.com` and `analytics.twitter.com`.

## Decision

- **A reserved variable, `WEFT_X_PIXEL_ID`**, scoped as the variable was set (decisions 0109, 0200):
  production alone means previews carry nothing. Changing it redeploys.
- **At build time, in the build flow** — not at serve time, and not in the framework build hooks
  (decision 0147's Gatsby hook wraps one framework's build; this is not one framework's feature). The
  agent puts the snippet in every `.html` file of what the build serves (`DeploySpec::serves`: the
  output folder a build names, or the project's own folder). Every page that
  exists as a file when the build ends is covered, on whichever path the router later serves it, the
  page-cache path included. Serve-time injection leaves app-rendered pages out just the same, and
  puts a rewrite in the component designed not to touch a body.
- **One implementation, two entry points.** The putting is `weft_os::pixel`, shared: the agent
  (`bins/agent/src/pixel.rs`) over a build's folders, and `weft-pixel <folder>` over a folder a
  workflow built — its own small bin, since the gate runner may depend on nothing. A test holds
  the two paths' pages to the same bytes.
- **The rules of the putting.** Only `.html`; before `</head>`, in any case. A page already carrying
  the snippet for that ID is left, so a build run again never doubles it. A page with no `</head>` is
  left and counted. Nothing is written through a link, and the walk never enters what the router never
  serves (`weft_domain::never_served`). The log is told counts, never the ID. A value that is not an
  ID — X's are letters, digits, `-` and `_` — fails the build instead of breaking the snippet.
- **weft.sh's own pipeline.** The `web` job maps the repository secret `WEFT_X_PIXEL_ID` into the build
  step's env, beside `PUBLIC_POSTHOG_KEY`, and after the build runs `weft-pixel` over both
  outputs: `web/site/dist` and `web/dashboard/out` (app.weft.sh), one ID for both. There, no
  ID set means the step says so, puts nothing in, and succeeds — a missing pixel never fails a
  deploy, where the PostHog key hard-fails. The secret joins the workflow supply check's
  `PUBLIC` list (decision 0215).

## Not covered

Pages a process renders as asked for (`Serves::App`) and a Dockerfile build's pages, inside its image:
no page on disk, and the router's proxy is not made to buffer bodies for them; such an app carries the
snippet itself. Nor does Weft loosen a project's CSP.

## Not yet

**Conversion events and the Conversions API.** The base snippet only. The `twq('event', ...)`
calls a signup or purchase sends, and X's Conversions API, are separate engineering.
Nobody should read base-pixel coverage as conversion tracking: until that work lands, X sees visits
and nothing downstream of them.
