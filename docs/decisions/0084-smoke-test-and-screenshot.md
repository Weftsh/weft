# 0084: A smoke test and a screenshot of each preview

Date: 2026-12-05. Status: accepted.

## Question

The PRD's branch preview: "Push a branch → build → branch--app.<previews-domain> behind GitHub sign-in → bot comments
the link and a smoke-test screenshot on the PR." The comment (decision 0032) said where the preview is and how its
build went, but not whether the preview answers or what it shows. Who requests the preview and takes the picture, with
what browser, how do they get past its sign-in, and where does the picture live so a pull request can show it?

## Decision

- **The server that built the preview takes it**, once for each preview deployment it builds, as soon as its routing
  table routes the preview's host to that deployment: the control plane never runs customer code, and the preview's
  own server has the app beside it. Production is not smoke-tested: its uptime checks do that (decision 0055).
- **The smoke test** is `GET /` on the preview's host through the router beside the agent, as a visitor's request goes
  (its routes, files, functions, and a wake if it is frozen), within 30 seconds, following no redirect: the status it
  answered and how long it took, or why nothing answered.
- **The screenshot** is the same page at 1280×800 in headless Chrome, given 10 seconds to settle. Chrome runs as a
  build command does (decision 0062), in a container as `nobody` on the server's network, with a pinned Chrome image's
  filesystem as its whole root (none of the server's programs, folders or settings), as `weft run` runs against an image
  (decision 0083). The image is `chromedp/headless-shell`, pinned by its digest, built once on each server by the same
  image builder a Dockerfile app uses (decision 0077); `WEFT_SCREENSHOT_IMAGE` names another. An image rather than the
  system's packages: Ubuntu ships Chromium only as a snap, which does not run in a container, and Google's Chrome for
  Testing has no arm64 build. A server that cannot build images (no buildah) smoke-tests without a screenshot and says
  so.
- **Past sign-in as the server's own request.** The smoke test carries the server's own key, as its crons and jobs do
  (decision 0056). Chrome cannot send a header, so the agent gives it a grant instead: the time it runs out (two
  minutes on, counted once Chrome's image is there: a server's first takes minutes to fetch) and an HMAC-SHA256 of the
  host and that time under a key derived from the server's own (so those bytes sign nothing else), in a query parameter (`weft-smoke=<until>.<tag>`). The router takes it only from the server
  itself, for that host alone, until it runs out, and refuses one that claims to hold longer than two minutes: it
  answers with a redirect (303) to the same address without it and a cookie (`weft_smoke`, `HttpOnly`) that holds it,
  and takes that cookie off every request, whoever sends it, before an app sees it. Such a request is the server's
  own, past the firewall and sign-in, counted in the access log as one.
- **The picture stays on the customer's server.** The agent keeps it in its data directory
  (`screenshots/<deployment>/<token>.png`) and the router serves it on a host that routes to that deployment, at
  `/_weft/screenshots/<token>.png`, the token 128 random bits, to anyone who has that address and through the
  project's firewall, without sign-in and without waking the app: GitHub shows a comment's images through its own
  proxy, which signs in to nothing. The control plane keeps the address, never the picture.
- **The deployment keeps the result** (`smoke` on each deployment in `deployments.list`, and so in the MCP tools), from
  the report of a server of the deployment's own team, for a preview deployment of one of its projects
  (`POST /v1/agent/smoke-tests`); a second report replaces the first. `weft deployments list` prints a `smoke test:`
  line under it. **The comment** shows it under the table, "Smoke test: `GET /` answered 200 in 312 ms", with the
  screenshot, linked to the preview.

## Why

- The preview's server is where its app, its routes and its files are, and where customer code already runs; a
  browser loading the preview is customer code.
- A grant for one host for two minutes opens that preview and nothing else, and only from the server itself: the
  page's own scripts never see it (the redirect happens before any page, the cookie is `HttpOnly`), and the app never
  receives it.
- A picture served by the preview's own server keeps the customer's content on their servers, as the PRD's storage
  does, and goes away with the preview.

## Consequences

- Anyone who can read the pull request, or who has the picture's address, sees the preview's front page as it was
  then, though the preview itself asks them to sign in.
- A firewall that keeps out GitHub's addresses keeps the picture out of the comment; the smoke test still shows.
- The first screenshot on a server pulls the Chrome image (about 100 MB) and takes longer; later ones take seconds.
- An image named by `WEFT_SCREENSHOT_IMAGE` without chromedp's `/headless-shell/headless-shell` is run by its
  entrypoint, taken to be Chrome; one with neither has no screenshot, and says so. `WEFT_SCREENSHOT_IMAGE=""` turns
  screenshots off. When `GET /` answered but there is no screenshot, the comment and the CLI say why ("…; no
  screenshot: Chrome took longer than 60 s").
- chromedp's builds of Chrome (158 and 159) never draw in Weft's cloud development sandbox: every process waits, while
  Chrome for Testing 158 on the same machine draws in a fraction of a second. Hand runs there use a local image made
  from that Chrome (`tools/e2e/chrome-image.sh`), so chromedp's own image has not been seen drawing a preview yet.
- A preview frozen when its turn comes is woken by its smoke test, and freezes again when idle.
- Nothing here can happen at once in a way that matters: each deployment's result is its own, a later report replaces
  an earlier one, and the comment already shows only the branch's newest deployment. No model is needed.
