# 48. A project's production branch

The stack (`tools/e2e/up.sh`), with `acme/counter` given a `trunk` branch whose server answers "trunk" and the value of
`WHERE` (its `main` left at v1, which counts requests). The control plane was restarted on the new build against the
stack's Postgres, which applied migration 0034: every revision and job already there was marked production or preview
by its branch (4 production revisions of main, 1 preview), and `weft projects get shop` showed `branch  main`.

```sh
$W projects create ledger --repo acme/counter --production-branch trunk
$W env set ledger WHERE production --environment production; $W env set ledger WHERE preview --environment preview
$W deploy ledger --dry-run; $W deploy ledger --branch main --dry-run
$W deploy ledger; r ledger.weft.localhost /
$W deploy ledger --branch main; r main--ledger.preview.weft.localhost / -H "x-weft-protection-bypass: $BYPASS"
$W projects update ledger --production-branch main; r ledger.weft.localhost /
$W deploy ledger; r ledger.weft.localhost /
WEFT_TOKEN=$AGENT $W deploy ledger --branch trunk --dry-run   # an agent token made with --project ledger
WEFT_TOKEN=$AGENT $W deploy ledger --branch main --dry-run; WEFT_TOKEN=$AGENT $W projects update ledger --production-branch trunk
$W dev ledger   # in a checkout of trunk, then of main
```

Creating it printed `branch  trunk` among its details. The dry runs said "Would deploy trunk of ledger to production"
(it goes live at https://ledger.weft.localhost) and "Would deploy main of ledger as a preview". Once built, production
answered "trunk production": the trunk build had production's variables. Main's build stayed a preview: its URL asked
for a GitHub sign-in, and with a bypass token answered "1", while production still answered "trunk production".
Changing the branch said "Updated ledger: from its next deploy" with `branch  main`, and production still answered
"trunk production" until main was deployed again; the dry run then said it would replace trunk's deployment, and once
built production answered "1". The main build made while trunk was production's stayed a preview in the list. The agent
token deployed trunk as a preview, and was refused main and the branch change ("this token reaches the previews of
ledger only", exit 4). Through `weft mcp`, `create_project` and `update_project` both listed `production_branch`;
`update_project` moved it to trunk, and refused `-x` ("`-x` is not a branch name git allows"). `weft dev ledger` said
"ledger runs at http://ledger.localhost" in a checkout of trunk, the project's branch then, and
"http://main--ledger.localhost" in one of main.

The repository's default branch, through Weft's GitHub App (flow 23's stand-in, with `acme/legacy`'s HEAD on
`master`). The control plane was restarted on the new build, and the App installed on `acme` for legacy, shop and site.

```sh
$W projects create heritage --repo acme/legacy; $W deploy heritage; r heritage.weft.localhost /
$W projects create legacy2 --repo acme/legacy --production-branch release
$W projects create plain --repo acme/site   # not covered by the installation then
# the GitHub stand-in stopped
time $W projects create offline --repo acme/legacy; grep "default branch" cp.log
```

`heritage` was made with `branch  master`, without being told it; its deploy cloned master with the App's token and
production answered "legacy on master, production". `legacy`, made from the same repository before
the restart, had `main`: its build failed ("acme/legacy at main was not found: check the branch, and that Weft's GitHub
App reads it if it is private"), and `weft projects update legacy --production-branch master` and a deploy put master
live. The branch given wins over GitHub's (`legacy2` got `release`); `plain`, from a repository the installation did
not cover, got `main`. With GitHub down, `offline` was made in 13 ms with `branch  main`, and the control plane's log
said "GitHub did not say the default branch, so production's is main", with `repo=acme/legacy` and `error=GitHub could not
say: GitHub could not be reached`.

Then in the dashboard, signed in as octocat through the GitHub stand-in, on `offline` (main, which acme/legacy does not
have, and no deployments): Settings listed "Production branch" first with `main`. Saving `-x` was refused ("-x is not a
branch name git allows"); saving `master` said "Saved: the next deploy of master goes to production. Production serves
what it serves until then." and the line read `master`. On Deployments, the deploy form, open as the project had no
deployment, offered `master` ("master deploys to production; any other branch gets a preview of its own"); Deploy built
it, the row read "Ready / Production / master", the header "offline.weft.localhost ↗ Up", and `r offline.weft.localhost
/` answered "legacy on master". No console errors once signed in. At 390 px the line and its open form fit with nothing scrolling
sideways. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: A project's production branch: `ledger` made on `acme/counter` with `--production-branch trunk`, trunk live with its production variables and main a preview behind sign-in; the branch moved to main, production moving only on main's next deploy and the main build made as a preview staying one; a previews-only agent token held to the new branch; the same through MCP; `weft dev` naming production's URL on the project's own branch; migration 0034 on the stack's Postgres; a new project given its repository's default branch through Weft's GitHub App, and `main` at once when GitHub is down; the dashboard's Settings tab changing it, and its deploy form offering it, to a production that went live
- Result: Pass (decision 0065)
