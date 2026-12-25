# 188. One share link revoked from the dashboard

The dashboard's Access tab lists a project's share links beside its Share links row and revokes one, typed as a bypass
token is, as `weft share-links` does (decision 0186). Set up as for 187, with the dashboard built (`pnpm --dir
web/dashboard build`) and the control plane started with `WEFT_DASHBOARD_DIR` and GitHub's sign-in pointed at
`node tools/e2e/github.mjs 4793`, and `weft members add octocat`:

```sh
weft access allow shop share-links
weft share shop --branch review --days 2        # link A
# signed in as octocat, the Access tab of shop: Manage beside Share links, then make link B for review, 3 days
# open A and B in two browsers: each 303, then / 200
# Revoke beside B, type its id: B's browser refused within seconds, A's still let in
weft share-links list shop                      # B: "made by octocat …; revoked by octocat …"
```

Last run 12 December 2026: see below.

## Last run

- Date: 12 December 2026
- Flow: One share link revoked from the dashboard (decision 0186): set up as for 187, on 127.0.0.1:4792 with the dashboard built from this tree and served by the control plane, GitHub's sign-in answered by `tools/e2e/github.mjs`, and octocat added as a member; the router on :18782. Share links on; link A made with `weft share shop --branch review --days 2`. Signed in as octocat in Chrome (Playwright), Manage beside Share links on shop's Access tab opened the list and the form; link B made there for `review`, 3 days, read "Anyone with this link can open the preview for 3 days." Browser a opened A and browser b opened B (curl, each 303 then 200, "shop review"). The row read "On: 2 links open previews for anyone who has them, each until it runs out.", and the list "review · made by octocat just now · runs out in 3 days" and "review · made by the operator's token just now · runs out in 2 days", each with Revoke, at 1280 and 390 px, neither scrolling sideways. Revoke beside B opened "Revoke shl_…?" saying "Whoever has this link can no longer open review's preview of shop, from each router's next refresh, in browsers that already opened it too. shop's other links go on working. This cannot be undone.", its button shut until B's id was typed. Once it closed, B's row read "revoked by octocat just now" with no Revoke, the row "On: one link opens a preview for anyone who has it, until it runs out."; browser b was refused 11 ms later (401), browser a still answered 200, B opened afresh was refused (401, "This share link does not work: ...") and A opened afresh let in. `weft share-links list shop` said "made by octocat 4s ago, runs out in 3 days; revoked by octocat 1s ago" for B, revoking B again "already revoked by octocat: nothing changed.", and `weft activity` showed octocat's `share.create` and `share_links.revoke`
- Result: Pass
