# 149. A private project's pull request

The stack of flow 148, started again with `WEFT_GITHUB_TOKEN=stand-in` so the control plane comments in the GitHub
stand-in (`tools/e2e/github-prs.mjs`), shop private since flow 142.

```sh
git -C /tmp/weft-e2e/git/acme/shop.git branch feature/login main
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=31'
$W deploy shop --branch feature/login            # then wait for it to run
curl http://127.0.0.1:4701/_comments             # pull request #31's one comment
r feature-login--shop.preview.weft.localhost /   # 404
```

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A private project's pull request (decision 0167): on `up.sh`'s stack started with `WEFT_GITHUB_TOKEN=stand-in`, shop private since flow 142, pull request #31 opened from `feature/login` on the GitHub stand-in and the branch deployed; its one comment read "Failed" (the branch was not in the stand-in's acme/shop yet), then, edited once the branch was made and deployed again, "| Ready | Private: `http://shop.internal` | `rev_…` at `6a095b7` |" and "shop is private: it has no public address, and only this branch's previews of the projects in its networks reach it", with no `https://` link and no smoke test; the preview's name answered a visitor 404. `weft deploy` and `weft deployments list` still print the preview's public URL, still to change
- Result: Pass
