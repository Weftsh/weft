# 18. The dashboard

Build it once (`pnpm --dir web/dashboard build`) before `tools/e2e/up.sh`, which then serves it on :4700. In
Chrome, open `http://127.0.0.1:4700/`: it asks you to sign in with GitHub, which goes to the stand-in on :4701;
sign in as a member (`hubot`). The header names hubot, and the list shows the team's projects (`shop`, `site`).
Make `notes` from `acme/site`: it joins the list, "Made notes." is said, `$W projects list` shows it, and
`$W activity` says hubot made it. Making `blog` (the other team's, flow 17) says, under the form, "blog is
taken: a project's name is its address on the platform, so pick another". Sign out: the page asks you to sign
in again, and the old cookie is 401 on `/v1/projects`. Sign in as `monalisa` (on no team): the page says
"signed in with GitHub as monalisa, who is not a member of a team yet: ask a member to add you with `weft
members add monalisa`". The only failed responses the page saw were `/v1/me`'s 401 while signed out and the
409; the first run found a 404 for an icon the page asks for, now `app/icon.svg`. Look at it at desktop and
phone widths, light and dark.

Each row of the projects page says whether the app is up. With `blog` deployed, `docs` deployed from a branch
that does not exist (`$W deploy docs --branch nope`), `site` live with a failed `nope` after it, and the agent
stopped (`pkill -x weft-agent`) while `api` makes its first deploy and `shop` builds
`feature-chat`: api "Building · main, its first deploy" (an amber dot that pulses), blog "Live · main@e501db0 ·
13 seconds ago" with its address, docs "Failed · nope", shop "Live" with a "Building feature-chat" chip, site
"Live" with "nope failed", web "Not deployed yet · acme/site" and no address (an address that serves nothing earns
no place). `$W projects list --json` carries the same `production` and `newest`. Start the agent again
(`tools/e2e/up.sh`): within three seconds, with nobody reloading, api turns "Live" and shop's chip goes. The first
run found `web`, deployed with srv_a's 2,048 MB all set aside, saying "Building" with a pulsing dot for as long as
anyone watched: nothing could take it, and nothing said so. Every waiting deployment now carries why (`waits`, what
a dry run says): api and web read "Waiting for a server · no server labelled `prod` has 512 MB free (the most free
is 0 MB)" with a still dot, shop's chip "feature-chat waits for a server" (previews need 256 MB), the project page
says the same under the row, and `$W deployments list web` adds "waiting for a server: …" under it. api had been
waiting, not building, all along. Last run 3 December 2026.

Then a project's page, from a fresh stack (`tools/e2e/down.sh --wipe`, then `$W deploy site`). Open `site` from
the list (`/project/?name=site`): its production deployment is first, "Ready", "Production", with its commit and
how long ago. Press Deploy (branch `main`): a new row says "Building", and within about two seconds the real
agent has built it and the page, which reads the list again every two seconds while a build runs, shows it
"Ready" and "Production". Roll back: production moves to the row before, marked "Rolled back"; Promote on the
newest moves it back. `$W deployments list site` agrees at each step, and `$W activity` credits hubot with the
deploy, the rollback and the promote. Deploy branch `feature-x`, which `acme/site` lacks: its row ends "Failed"
with "acme/site at feature-x was not found: check the branch, and that Weft's GitHub App reads it if it is private (`weft github repos`)". Promote and Roll back carry
`data-agent-confirm`, so a browser agent leaves them to a person. The first run showed every deployment as made
"in 57,692 years": the API's times are milliseconds and the page read them as seconds (`src/when.test.ts` now).

The tab as redesigned, on `shop` with srv_a full. The deploy form is folded behind "Deploy a branch" while the list
has rows (open at first on a project with none) and opens in place; the header shows production's address only while
production serves something, else "Not in production yet". Deploy `main`: the commit is the one production serves, so
its build is reused, the new row is "Ready" and "Production" within two seconds, and only it shows
`shop.weft.localhost`. Roll back: production moves to the row before ("Production", "Rolled back", the address), and
the newest row now shows `main--shop.preview.weft.localhost`, the branch's preview address, which serves it; the
four older rows show no address, because none opens them. Promote on the newest: back to production, and
`r shop.weft.localhost /` answers from it. `feature-chat` reads "Waiting for a server" with a still amber dot and
"no server labelled `preview` has 256 MB free (the most free is 0 MB)". At 390 px the tab row ends in a fade at
"Access" while tabs wait beyond it; the first try of that fade let the row widen the page, which then scrolled
sideways (its wrapper is `min-w-0` now). Last run 3 December 2026.

Then the Variables tab (`/project/?name=shop&tab=variables`), on `shop`, whose server prints `GREETING`. Set
`GREETING` to `from-the-dashboard`, unticking Previews: "Set GREETING for production. It applies from the next
deploy." The row says "GREETING", "Production", "set just now"; the value field is empty again and the value is
nowhere in the page. `$W env list shop` shows `GREETING  production` and no value. Deploy from the Deployments
tab: `r shop.weft.localhost /cart` says `greeting=from-the-dashboard`, and `$W activity` credits hubot with the
`env.set` and the deploy. Remove opens a dialog, "Removes GREETING from every environment of shop: deploys from
now on run without it. This cannot be undone.", whose Remove stays shut until `GREETING` is typed in full; then
"No variables yet", `$W env list shop` says shop has none, and after a deploy the app says `greeting=undefined`.
A name like `9LIVES` is refused under the form with the API's words, `9LIVES` drawn as code. The first run read
"set now" (Intl's word for the last second; "just now" since, in `src/when.test.ts`) and showed the API's and
the empty states' backticks as written (`spans` in `web/ui` since, with its tests). Look at it at desktop and
phone widths, light and dark, with the dialog open.

Then Domains and Logs, on `shop` deployed to production. On the Domains tab add `www.shop.example`: "Added
www.shop.example. Make the record below at the DNS provider for shop.example: production answers on
www.shop.example once it resolves.", its row showing `CNAME www shop.weft.localhost` (flow 47; this read "Point its
DNS at the server running shop" before decision 0064), and `r www.shop.example /cart` answers `shop v1`.
Remove it through the dialog ("shop's production stops answering on www.shop.example at once, for everyone who
visits it", shut until the domain is typed): the page says "No custom domains yet", and the router answers "No app
is deployed at www.shop.example". `$W activity` credits hubot with both. On the Logs tab the last lines of shop's
stream show oldest at the top, with each line's time, process (`web`, `cron`) and text. `r shop.weft.localhost
"/cart?from=dashboard-follow"`: its line arrives in about four seconds (the agent's flush, then the page's read every
two). Pause, request `?from=dashboard-paused`: eight seconds later the page still lacks it; Resume, and it arrives.
`$W logs shop` shows the same lines. The Add domain button sat 2 px below its input; it is level now.

The two tabs as redesigned, on `shop` with production live. Variables leads with its list; "Set a variable" opens
the form in place (open at first while there are none). Each row says where it applies in one phrase ("Production
and previews", or "Production only" as the exception) and when it was set. Set `GREETING` to `hej`: its row, and
`LATE_KEY` set from the CLI a minute before, carry "Production gets it on its next deploy", and that is true:
`r shop.weft.localhost /` still says `greeting=hello`, since a deploy keeps the variables it was built with. `$W
deploy shop`: production says `greeting=hej`, and on a reload both chips are gone. Domains, with none yet, shows its
form open at first and "No custom domains yet: shop answers on shop.weft.localhost" under it; add `www.shop.test`
and it is listed, and `r www.shop.test /` answers from production. Last run 3 December 2026.

Then a browser's AI agent. No browser here offers WebMCP yet, so a Playwright script plays one: it gives the page a
`document.modelContext` that keeps the tools registered with it (as `agents.feature`'s steps do) and calls them.
Signed in as hubot on shop's Variables tab, the page registers `act`, `query` and `snapshot`. One `act` (Name
`AGENT_SET`, Value, untick Previews, press Save variable) answers `ok: true`, and nothing it answers holds the
value; `$W env list shop` shows `AGENT_SET  production`, and `$W activity` credits hubot (the agent acts in the
member's session). `snapshot` lists the fields and both rows' Remove dialogs, the Value field empty. An `act` that
presses Remove, types `AGENT_SET` and presses the dialog's Remove answers `ok: false`, told: Needs a person:
"Removes AGENT_SET from every environment of shop: deploys from now on run without it. This cannot be undone". Ask
them to do it themselves, on the page; there is no other way. The dialog stays open with the name typed, for the
person to press, and `$W env list` still has the variable. The first run quoted the consequence with its own full
stop before the closing quote's (`undone.".`); `allowStep`'s test holds that now.

Then the Servers page (`/servers/`, in the header beside Projects), with an `sshd` on :2222 and its `deploy` user
(flow 11). It lists `srv_a` "online", "512 MB of 2,048 MB set aside", running `shop`, taking production apps,
previews and builds. Connect `127.0.0.1`, user `deploy`, port `2222`: "Connected srv_… (deploy@127.0.0.1:2222).
Weft made it a key of its own", with the command that adds it (`ssh -p 2222 deploy@127.0.0.1 "mkdir -p ~/.ssh &&
echo 'ssh-ed25519 … weft@srv_…' >> ~/.ssh/authorized_keys"`) and a Copy button; the new row says "not installed"
and carries the same command. Add the key as it says, then press Install over SSH: Weft reaches the server with
that key and refuses, in a container without systemd, with "this server cannot run Weft yet:" and a line for each
thing to change (systemd; root or passwordless sudo, with the sudoers line drawn as code). Show the install command:
`weft servers install-script srv_… | ssh -p 2222 deploy@127.0.0.1 sudo -n bash`, the refusal still above it, and no
`wse1.` key in the page. Untick Previews on `srv_a` and
Save: "Saved: srv_a takes production apps and builds.", and `$W servers list` says it takes prod, build; tick it
again. The first run lost the refusal once the script was asked for (the two had one error between them); the
feature holds that now. Nothing scrolls sideways at 390 px. Last run 3 December 2026.

The install command, copied from the page and run as it is (a browser's session is given no install script): `up.sh`
given a release of this tree's agent and router (`WEFT_RELEASES_URL=http://127.0.0.1:4799`, packed as in flow 40), an
`sshd` on :2222 and :22 that lets `deploy` (passwordless sudo) and root in with the person's own key, never Weft's, and
`tools/e2e/systemctl` first on both their `PATH`s. As octocat, two servers connected on the page, `weft login`, then
each row's command:

```sh
weft servers install-script srv_rqbr87sq2k2xknne | ssh -p 2222 deploy@127.0.0.1 sudo -n bash   # 11 s
ssh -p 2222 deploy@127.0.0.1 sudo -n weft-uninstall                                            # one machine, two servers
weft servers install-script srv_kvaddqm1pyfw7b3f | ssh root@127.0.0.1 bash
```

Each ended "Weft is installed: this server's agent calls http://127.0.0.1:4700 as srv_…", and each server came online,
about a minute and a half later here, where the agent first waits for a runtime service that cannot start. The press sent
nothing to the API. The page's own session, asking for the script before the install and after it, got 403 naming
`weft servers install-script`, and `weft activity` has both as octocat's, refused. Last run 23 December 2026.

Then a project's Access tab (`/project/?name=shop&tab=access`), checking each change at the router. It lists "Your
team's members" (`team-members`) and says "Production is public." Let in `user:octocat`: `$W access show shop`
lists it. Ask for sign-in on production: the page says "Production asks for sign-in too, and lets in the same
people.", and `r shop.weft.localhost /` goes from 200 to 401 within a second or two (the router's policy refresh);
Make production public, and it is 200 again. Both buttons carry `data-agent-confirm`. Share links are off until
"Turn share links on"; then a link for branch `review` (pushed to `acme/shop` and deployed, so
`review--shop.preview.weft.localhost` is 401 to anyone) lasting 3 days: "Anyone with this link can open the
preview for 3 days.", and the router answers the link with 303 and a `weft_share` cookie, which opens the preview
(200). Stop letting in share links: that cookie is 401 again within a second or two. Stop letting in octocat:
`$W access show shop` is back to `team-members`. At 390 px the first run left the open tab (Access, the fifth)
off the edge of its row; the row now scrolls it into view, and a step holds that. Last run 3 December 2026.

On the same tab, Bypass tokens: "shop has no bypass tokens", and the review preview is 401 with no token. Make a
token: it is shown once (68 characters), `$W bypass list shop` lists its id for `previews`, and `curl` with it in
`x-weft-protection-bypass` opens the preview (200) within a second or two; the same token with two characters
changed is 401. After a reload the page lists the id and scope and never the token. Revoke it, typing its id: "shop
has no bypass tokens", the CLI agrees, and the token is 401 within a second or two. Nothing scrolls sideways at
390 px. Last run 3 December 2026.

The Access tab as redesigned: four lines, Previews, Production, Share links and Bypass tokens, each saying how it
stands with one button beside it, so the whole tab fits on one screen at 1280 and at 390 px. "Change" on Previews
opens the list and the form in place: let in `org:acme`, and the line reads "Your team's members" over "Everyone in
the GitHub organisation acme". "Ask for sign-in on production" acts at once (it carries `data-agent-confirm`): the
line reads "Production asks for sign-in too, and lets in the same people.", `r shop.weft.localhost /` is 401, and
after "Make production public" 200 again. "Turn share links on" turns the line to "On: …" with "Share a preview",
which opens the form: a link for `feature/x` lasting 3 days points at `feature-x--shop.preview.weft.localhost`; "Turn
share links off", under it, puts the line back to "Off: …" and `$W access show shop` no longer lists them (share links
are no longer one of the Previews line's names: they have their own line). "Manage" on Bypass tokens lists them and
the form: make one, and the line reads "One opens protected previews…"; revoke it, typing its id, and the token shown
a moment before goes too, rather than staying on screen as if it still opened anything (a scenario holds that). After
all of it `$W access show shop` is `team-members` and public, and `$W bypass list shop` is empty. Last run 3 December
2026.

Then a project's Settings tab, on `mono`: a repository pushed to `acme/mono` with `index.html` at its root and in
`apps/web` and `apps/docs`, and a project made from it with `$W projects create mono --repo acme/mono`. Set the
root directory to `apps/web/` and Save: "Saved: mono builds from apps/web from its next deploy.", the field now
reads `apps/web` (as the API keeps it), and `$W projects get mono` says `root  apps/web`. `$W deploy mono`, and
`r mono.weft.localhost /` answers "mono web"; set `apps/docs` and deploy: "mono docs"; clear it and deploy: "repo
root". `../etc` is refused in the API's words, with `../etc` drawn as code. Nothing scrolls sideways at 390 px.
Last run 3 December 2026.

The Settings tab as redesigned, in the Access tab's lines: "Root directory" says "The repository's root" with
"Change" beside it, which opens the field in place; "Builds with" says where a build's commands come from. On `shop`:
Change, `apps/web/`, Save: "Saved: shop builds from apps/web from its next deploy.", the line reads `apps/web`, the
header `acme/shop · apps/web`, and `$W projects get shop` agrees; clear it and Save: the line is "The repository's
root" again and the API has no root directory. At 390 px each line stacks its label, state and button. Last run 3
December 2026.

Then the Team page (`/team/`), with a second browser. Members lists hubot ("you"). Add `monalisa`, and choose hubot at
the stand-in: "Added monalisa: they can sign in with GitHub, use the API and open previews.", and monalisa, signing in elsewhere, sees the team's
projects; remove monalisa, typing that login, and on reload monalisa sees "You are not on a team yet". On Tokens, run
the command the page writes for `claude` on `shop` for 3 days: "Made claude (tok_…): it reaches previews of shop, for
3 more days.", and the token given to the real CLI as `WEFT_TOKEN` answers `weft whoami` as that agent and lists shop's variables, but `weft
members list` is refused ("an agent token cannot do this") and so is `weft projects get mono` ("this token reaches
shop only"). After a reload the row says "Reaches previews of shop, for 3 more days · hubot's" and the token is
gone from the page; revoke it, typing its id, and `weft whoami` with it is refused. Activity lists those four
changes newest first, each as the operation and the path it named. At 390 px the header's login crowded its new
Team link; it now shows from the small breakpoint up. Nothing scrolls sideways at 320 or 390 px. Last run 3
December 2026.

The Team page as redesigned, signed in as octocat. Members leads with its list; "Add a member" opens the form in
place: add `hubot`, choose octocat at the stand-in, which asks for an account, and "Back to your team" lists both. (Last
run 23 December 2026, once GitHub confirmed who adds: loading the page after it again added nobody; choosing hubot at the
stand-in gave "octocat asked, and GitHub says that you are hubot"; `two words` stayed in the form; the page's own session,
asked in its console for `POST /v1/members`, answered 403 naming `weft members add`; with `WEFT_OPEN_SIGN_UP=1` the page
said that hubot is asked, and then has been asked, with the link to say yes.) Tokens, with none, shows its form open at first under "New token", with
what a token reaches above it; "two words" as the name is refused under the field, and `claude` for `shop` for 7 days
writes `weft tokens create --name claude --project shop --days 7`. Run where octocat ran `$W login`, it prints the
token; within seconds, without a reload, the list reads "Reaches previews of shop, for 7 more days ·
octocat's, made just now", as `$W tokens list` does. Closing "Advanced" over 400 days leaves it open, with its reason. The page's own session, asked in its console for `POST /v1/tokens` or a project's `/runs`, answers 403 and
names the command, and Activity marks both refused (last run 23 December 2026). Activity reads as sentences, newest first: "octocat
made a token", "octocat added a member", "the operator's token disconnected hetzner", "octocat rolled shop back",
"the operator's token made a project (4 times)" for four in a row; hovering one shows what the log keeps
(`tokens.create /v1/tokens`). At 390 px each time sits under its sentence. Last run 3 December 2026.

Then cloud accounts, on the Servers page, with the Hetzner stand-in of flow 19 on :4702. Connect Hetzner in `fsn1`,
at most 2 servers, with the token `bad-token`: the form says the provider refused it, in Hetzner's words, and
nothing is connected. With the token from `$E/hcloud-token`: "Connected hetzner in fsn1: Weft may run up to 2 servers
there. Make one with its Make a server button, or with `weft servers create hetzner`.", the row reads "Hetzner fsn1",
"0 of at most 2 servers running", and neither the page nor `$W clouds list` shows the token (its field is marked
secret for browser agents). Choose Dry run under Autoscaling: "Autoscaling in hetzner is a dry run: the Team page's Activity says what it would
do, and nothing is done.", and `$W clouds
list` says `dry-run`. Make a server: a row `srv_…` appears in the list above, "provisioning", "Made in hetzner fsn1",
and the stand-in's log shows the create. Disconnect is refused in the API's words, "hetzner still runs servers Weft
made: destroy them first with `weft servers destroy <id>`", the command drawn as code (the first run showed its
backticks; `Confirm` reads its error through `Words` now). Destroy the server, typing its id: the row goes and the
stand-in deletes it; then Disconnect, typing `hetzner`: "No cloud accounts yet". `$W activity` credits hubot with the
connect, the scaling, the create, the destroy and the disconnect. Nothing scrolls sideways at 390 px. Last run 3
December 2026.

The Servers page as redesigned, on the stack with srv_a full and the Hetzner stand-in up. The list leads, under
"Servers" and "Where your apps run. They are your team's alone."; "Add a server" opens one panel that asks which
kind, "A server you have" (the SSH form, with what happens next in a line) or "Servers Weft makes in your cloud"
(the cloud form, likewise). srv_a's row reads "online", "agent 0.0.0", a full bar and "2,048 MB of 2,048 MB set
aside · full: new apps wait for another server" in amber, "Runs site previews site docs previews shop blog", and
"Takes production apps, previews and builds" with a Change link that opens the checkboxes in place. Connect Hetzner
in `fsn1` from the panel: "Connected hetzner in fsn1…", and a "Cloud accounts" section appears under the servers
(it is not drawn while there are none). Make a server: a row "provisioning", "Made in hetzner fsn1", with Destroy.
`$W servers destroy` and `$W clouds disconnect hetzner` cleared both. No sideways scroll at 390 px with either form
open. Last run 3 December 2026.

Then importing from Vercel, on the Projects page, with the Vercel stand-in of flow 20 on :4703, from a fresh stack.
The token `bad-token` is refused ("Vercel: the host refused the token: Vercel did not accept the token for this
project or team"), `nothing-here` is not found, and `loose` is refused with what to do, `weft projects create` drawn
as code (the first run told a person on the page to "import into it with --name", the CLI's flag; the API now says
"by its name", and a step holds that). `storefront`: "Imported storefront from Vercel as a new project, storefront.
Variables: GREETING. Domains: www.storefront.example.", with the five things left behind listed in the API's words;
the token is nowhere on the page and its field is empty, the project joins the list, and `$W env list storefront`
and `$W domains list storefront` agree. Open storefront goes to its page. Imported again as `store-two`, at 390 px:
made, with `www.storefront.example` listed as already belonging to storefront. Nothing scrolls sideways. Last run 3
December 2026.

## Last run

- Date: 2026-12-03
- Flow: The dashboard: sign in with GitHub, see and make projects (the CLI sees them too), each row saying whether its app is live, building or failed, a taken name refused in words; a project's page: deploy, watch the real agent build it, roll back, promote, a branch that does not exist fails in words; sign out; someone on no team told how to join; variables: set one for production only from the browser, the app gets it on the next deploy, the page and the CLI never show its value, removed after typing its name; domains: one added from the browser is served by the router, and refused once removed; logs: a request's line arrives while the page is open, Pause holds it back, Resume catches up; a browser's agent (WebMCP) sets a variable in one call without seeing its value, and is told to ask a person when it tries to remove one
- Result: Pass, after six fixes (an icon, fields misaligned, times read as seconds, "set now", backticks shown as written, a button 2 px off its input)
