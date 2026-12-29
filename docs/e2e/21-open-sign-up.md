# 21. Open sign-up

From a fresh stack open to sign-up: `tools/e2e/down.sh --wipe`, then `WEFT_OPEN_SIGN_UP=1 tools/e2e/up.sh` and
`tools/e2e/repos.sh`. In Chrome, sign in at `http://127.0.0.1:4700/` as `monalisa`, whom nobody added: the Projects
page says "No projects yet" (not that they are on no team), and the Team page lists them alone, "you". Make `mona-site`
from `acme/site`: `$W projects list` (the operator's, the first team) does not have it. On the Servers page connect
`127.0.0.1`, user `deploy`, port `2222`, and show its install script: its key is `wsa1.team_gh_monalisa.<id>.…`, and
`$W servers list` does not have the server. Start an agent as `<id>` with that key in its environment and a router
on :8081 (as flow 16 does): the row comes online, and a deploy of `mona-site` from their page is claimed and built by
that agent alone and goes "Ready"; `curl -H "Host: mona-site.weft.localhost" 127.0.0.1:8081` answers "site v1", and
the first team's router on :8080 answers 404 for it. `$W activity` lists nothing of theirs. Two tabs signing in as
`hubot2` at once leave one row for him in `members` (`team_gh_hubot2`). Her servers page has no sideways scroll at
390 px. This part was last run on 3 December 2026.

## The quick start's own steps

"On the hosted Weft" in [the quick start](../quick-start.md), as somebody nobody added, with the words on the page. What a
local run has to change:

- In place of https://app.weft.sh, this tree's control plane at `http://127.0.0.1:4700`, open to sign-up, with the plan
  through Stripe's stand-in and no server of its own, told to install the published release:
  `WEFT_OPEN_SIGN_UP=1 WEFT_E2E_STRIPE=1 WEFT_E2E_SRV_A=0 WEFT_RELEASES_URL=https://github.com/Weftsh/weft/releases/download
  WEFT_RELEASE_VERSION=0.1.35 bash tools/factory/stack.sh up`. `WEFT_API_URL` names it for the `weft` command.
- The server is this machine, with an `sshd` on port 22, `tools/e2e/systemctl` in `/usr/local/sbin` and the folder
  `/run/systemd/system`, which the check before an install looks for. Without that folder the row said "this server cannot
  run Weft yet: systemd is not running", and nothing was installed.
- Repositories and the GitHub App are the stand-in's: `WEFT_GIT_BASE=http://127.0.0.1:4701` in `/etc/weft/agent.env`
  once Weft is installed, and `systemctl restart weft-agent`, after which the agent takes a minute to call in here.

In Chrome, as monalisa: "Continue with GitHub", "Get your first app live", "Add a server", the address under "Host", "Connect
the server", the row's command run in a terminal, "Install over SSH", and "online" 96 s later. "Pick a repository",
`acme/hello` (one `index.html`), "Deploy", then "Running" and "Production", and the address answered 200 with the page.
"Install Weft's GitHub App" on `monalisa/shop-window` put it in the list as private; its deploy was refused with "Your first
app is live. Add a card to keep deploying", as the page says. As cloudy, "Servers Weft makes in your cloud" against the
Hetzner stand-in: "Connect the account", "Make a server", and a row that said "provisioning".

With the `weft` command alone, as hubot, on the same machine with Weft taken off it first: `install.sh`, `weft login`, `weft
servers connect`, the key's command, `weft servers install` (6 s, the packages being there already), `weft servers list`,
`weft projects create`, `weft deploy` and `weft deployments list`, whose line with `*` named the address that answered 200.

Not run: app.weft.sh itself, GitHub itself, a real cloud account, whose servers would boot and call in, and a certificate:
names under `.localhost` stay on plain HTTP, so the address was opened with `http://`.

## Last run

- Date: 2026-12-29
- Flow: The quick start's hosted way: someone new signs in, connects a server over SSH, installs Weft on it, picks a repository and opens the live app, in the browser and then with the `weft` command alone; a private repository through the GitHub App; the card asked for after the first app; a server made in a cloud account, through its stand-in
- Result: Pass, with what a local run changes and what was not run named above. The first part (two teams that never see each other, two tabs signing in at once) was not run again
