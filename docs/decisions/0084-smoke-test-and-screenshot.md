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
- **The screenshot** is the same page at 1280×800 in headless Chrome, once it has loaded or after 10 seconds. Chrome runs as a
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
  That Chrome and the router alone know the grant: no reason the agent gives for a missing screenshot holds the grant,
  its tag, or a beginning of either of six bytes or more. `[redacted]` stands in its place (`Camera::take`,
  `bins/agent/src/screenshot.rs`). Only the end or the middle of one, with its beginning gone, would not be found:
  nothing known prints that, and the agent cuts what Chrome printed only at the ends of lines.
- **The picture stays on the customer's server.** The agent keeps it in its data directory
  (`screenshots/<deployment>/<token>.png`) and the router serves it on a host that routes to that deployment, at
  `/_weft/screenshots/<token>.png`, the token 128 random bits, to anyone who has that address and through the
  project's firewall, without sign-in and without waking the app: GitHub shows a comment's images through its own
  proxy, which signs in to nothing. The control plane keeps the address, never the picture.
- **The deployment keeps the result** (`smoke` on each deployment in `deployments.list`, and so in the MCP tools), from
  the report of a server of the deployment's own team, for a preview deployment of one of its projects
  (`POST /v1/agent/smoke-tests`); a second report replaces the first. What `GET /` answered is
  told at once, and the picture, or why there is none, in a second report (24 December 2026, below). `weft deployments list` prints a `smoke test:`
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
- A preview frozen when its turn comes is woken by its smoke test, and freezes again when idle.
- Each deployment's result is its own, and a later report replaces an earlier one. The comment is written by whoever was
  told of a change, several at once: which of them GitHub takes last does not matter (below).

## 24 December 2026: why chromedp's Chrome never drew, and what one picture held back (#724)

Until this day no server had drawn a preview with the default image: each smoke test ended "no screenshot: Chrome took
longer than 60 s", on GitHub's runner and in the development sandbox, idle or busy.

- **Why.** `--screenshot`, `--dump-dom` and `--print-to-pdf` are a part of the headless shell that Chromium can be built
  without, and chromedp builds it without: it imports Chromium's `build/args/headless.gn`, which has
  `headless_enable_commands = false`. The words are not in the program (`grep -c dump-dom headless-shell` is 0). Such a
  Chrome takes the flag without a word, opens the page and waits to be asked over DevTools. It is the program and not the
  machine, so it was so on every server.
- **The image stays, and is asked over DevTools**: `bins/agent/src/screenshot.sh`, run by the image's own bash in the
  container Chrome runs in, starts it with `--remote-debugging-pipe`, opens the page, waits until it has loaded and
  writes the picture where `--screenshot` was to. The container gets nothing it did not have: no port, no folder, and the
  agent still reads one file. Not from the agent: it would then speak with a browser that holds a customer's page.
- **Another image** (`WEFT_SCREENSHOT_IMAGE`) with chromedp's `/headless-shell/headless-shell` is asked the same way and
  needs bash; one without it is run by its entrypoint with `--screenshot`, as before.
- **Two reports.** The agent tells what `GET /` answered as soon as it knows, and takes the pictures in a loop of their
  own, one at a time. A preview's note belongs to the first loop until the control plane has taken the first report, and
  to the second from then on, so a report without a picture never replaces one with it, and an agent started again in
  between still takes the picture.
- **Two reports, two writers of one comment.** Each report brings the pull request's comment up to date on the side, and
  GitHub may take the first one's words last, without the picture. So whoever wrote the comment reads the deployment
  again, and writes again for as long as it has changed: in any control plane, with no lock.
  A write that GitHub did not answer counts as written, since it may have been. One cannot land long after it was given
  up on: GitHub ends a request itself after 10 s, and the control plane waits for 15 s.
  `specs/tla/PreviewComment.tla` holds it, and breaks for a writer that stops after a set number of times.
- **A page that moves on, or asks something.** Chrome never answers for a page on its way to another (a redirect by
  `<meta http-equiv="refresh">` or by script), so the picture is asked for again when the next page has loaded, when
  Chrome refuses, or after five seconds. A dialog (`alert`, `confirm`, `prompt`) is dismissed: the page and its picture
  wait for that. A page that loads itself again and again, or never stops running, may still get no picture.
- **One clock says that time is up**: the runner's, which stops Chrome's container after 60 s. The script waits for as
  long as it is left to, and ends early only when Chrome is gone. With a limit of its own it ended just before the
  runner's, as if Chrome had failed, and the comment gave Chrome's last line of log for the reason. That line now only
  follows it, where there is one: "no screenshot: Chrome took longer than 60 s, and last said `…`".
- **It draws on servers**: fresh Ubuntu 24.04, Ubuntu 26.04 and Debian 13 that Weft's install made, on x86-64 and arm64,
  each drew a preview with the default image, and so did GitHub's runner (heavy suites, run 51562190922). About 15 s
  after the first deploy on x86-64, the image's pull included; one to three minutes on arm64, which is emulated there.
- **Held by** the walk's `previews` area on GitHub's runner and by the `vms` suite, which draws a preview with the
  default image on each supported system.
