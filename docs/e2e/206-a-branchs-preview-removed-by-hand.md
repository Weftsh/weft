# 206. A branch's preview removed by hand

A person or an agent takes a preview away at once, and production keeps what it serves and can go back to (decision 0258).
On the stack, with a branch `feature/login` pushed to `$E/git/acme/shop.git` and `WEFT_GITHUB_TOKEN=stand-in` set before
`up.sh`, for the comment:

```sh
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=7'
$W projects create shop --repo acme/shop; $W deploy shop; ready shop
$W deploy shop --branch feature/login; ready shop; $W promote shop <that preview>; ready shop
$W previews remove shop feature/login       # "Removed the preview of feature/login: 1 deployment."; again: "removed already"
$W deployments list shop                    # `removed`, by whom, no address; production's row as it was
$W deployments logs shop <that preview>     # still what its build printed
curl http://127.0.0.1:4701/_comments        # "Removed", and no address
$W rollback shop; $W deploy shop --branch feature/login; ready shop      # the same address answers again
$W previews remove shop main                # refused, exit 6; a branch never deployed: exit 5
```

The preview's address answers 404 within a second, and `pgrep -af server.js` has production's process alone. The same
holds for one that was frozen (`weft projects update shop --freeze-previews 1`, then a minute), by the MCP tool
`remove_preview`, and while the project is taken down, which it stays. On the project's Deployments tab in the dashboard,
at 1280 and 375 pixels, "Remove preview" stands on the row with the preview's address alone, asks for the branch, and says
why in its dialog when it is refused (`$W projects update shop --production-branch feature/login` while it is open). The
dialog stays, with what was typed, while a newer deployment of the branch turns ready and takes the button to its row.
After it, no row of the removed preview offers an address, each says who removed it, and production's row keeps its own.

Last run 24 December 2026: see below.

## Last run

- Date: 2026-12-24
- Flow: A branch's preview removed by hand (decision 0258): `tools/factory/stack.sh up` on Postgres, apps as plain processes, shop from acme/shop with a branch `feature/login`. Deployed twice and promoted, so production served its own build of it. `weft previews remove shop feature/login` said "2 deployments."; its address, opened with a bypass token, was 404 within 0.15 s, the server ran no process of it, and production answered as before. The list had both as `removed`, "removed by the operator's token", with no address, and `weft deployments logs` gave 16 lines of each. Promoting either was refused; `weft rollback shop` served main's again; deployed again, the branch answered at the same address. Asked twice: "was removed already.", exit 0. main: exit 6; a branch never deployed: exit 5; an agent token of another project, and a previews token for main: exit 4. With `develop` as the production branch, the previews token removed main's: "stays for production", and production's row was as before. Frozen, then removed: out of the agent's `frozen.json`, 404. By MCP `remove_preview`: the comment on pull request 7 went from "Ready" with the link and the smoke test to "Removed", with no address. Taken down: removed, a deploy still refused. The Team page's activity at 1280 and 375 px: "removed a preview of shop" over the branch, nothing sideways
- Result: Pass
