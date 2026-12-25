# 72. A pull request's smoke test and screenshot

The stack of flow 1 (`tools/e2e/up.sh`, its agent root, so builds and Chrome run in runc containers), started with
`WEFT_GITHUB_TOKEN=stand-in`, so the control plane comments on pull requests in the GitHub stand-in
(`tools/e2e/github-prs.mjs`), and `WEFT_SCREENSHOT_IMAGE=localhost/weft-try-cft:158`, made by
`tools/e2e/chrome-image.sh`, or without it for the image a server takes. The shop app's
`feature/login` branch answers `/` with a sign-in page.

```sh
$W projects create shop --repo acme/shop && $W deploy shop && ready shop
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=7'
$W deploy shop --branch feature/login && ready shop
grep "smoke test of" /tmp/weft-e2e/agent-a.log
$W deployments list shop
curl http://127.0.0.1:4701/_comments
r feature-login--shop.preview.weft.localhost /_weft/screenshots/<token>.png -o shot.png
r feature-login--shop.preview.weft.localhost /
```

Production was not smoke-tested. Seconds after the preview was ready, the agent logged `smoke test of a preview
project="prj_…" revision="rev_…" host="feature-login--shop.preview.weft.localhost" status=200 millis=6`; the first shot
on the server built Chrome's image with buildah first. `weft deployments list` printed "smoke test: GET / answered 200
in 6 ms, screenshot at
https://feature-login--shop.preview.weft.localhost/_weft/screenshots/<token>.png", and pull request #7's one comment had
"Smoke test: `GET /` answered 200 in 6 ms" under its table, with the screenshot linked to the preview. Through the
router, signed out, the picture answered 200 `image/png` (1280×800: the branch's sign-in page, drawn past the preview's
own sign-in by the agent's grant), a made-up name 404, and the preview itself 401. The copy of Chrome's filesystem it
ran in was gone afterwards. Since 24 December 2026 the comment has the first line at once, and the picture, or why there
is none, once Chrome is done; the agent logs that as `screenshot of a preview`. With chromedp's image, the same run commented "Smoke test: `GET /` answered 200 in 4 ms"
and nothing more: Chrome had run out its 60 s, and the reason the agent sent was not shown. The comment and the CLI
now say it ("…; no screenshot: Chrome took longer than 60 s"). Before this, a stand-in started by hand with a relative
path held port 4701, so `down.sh` left it and `up.sh`'s own could not start: stop such a one by its pid. Last run 5
December 2026.

## Last run

- Date: 2026-12-05
- Flow: A pull request's smoke test and screenshot: shop's `feature/login` preview checked seconds after it was ready (`GET /` 200), its screenshot taken by Chrome in a container and linked from the pull request's one comment and from `weft deployments list`; production not checked
- Result: Pass, after a fix (a screenshot Chrome could not take in 60 s now says so)
