# End-to-end runs by hand

Every feature is tested by hand before it is called done (CLAUDE.md, "Standing instructions"): the real
binaries wired together as a user or an agent meets them, through the whole flow. This file is how to run the
core flows, what each should show, and when each last ran. A change to a flow runs it again and updates its
"Last run".

## The stack

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
tools/e2e/repos.sh            # three git repositories: acme/site (static), acme/shop (a Node server with a cron), acme/edge (a build output with middleware)
tools/e2e/up.sh               # Postgres on :55432, a GitHub stand-in (sign-in, the App, git) on :4701, control plane on :4700 (answering DNS on :5353), agent srv_a, router on :8080
source tools/e2e/env.sh       # $W is the CLI with the operator's token; r HOST PATH asks srv_a's router; ready PROJECT waits
tools/e2e/down.sh             # afterwards: stops Weft and the apps its agents ran (they outlive the agent, decision 0034)
tools/e2e/down.sh --wipe      # the same, and stops Postgres and removes its data and $WEFT_E2E: the next up.sh starts from nothing
```

The agent runs its apps in containers when it is root and runc is installed, as here, and says so as it starts:
"apps run in containers, each held to its limits" (decision 0047). `runc --root $WEFT_E2E/data-a/containers/state
list` shows them, and `down.sh` removes them. As anyone else it runs them in containers held to no limits, and
without runc as plain processes (`pgrep -f '^node server.js'` finds those).

`up.sh` starts whole, whatever was run before it, or starts nothing and says why:

- It makes the repositories itself when `$WEFT_E2E/git` is not there, and leaves them as they are when it is, with what a
  flow has pushed. Running `repos.sh` first still works, and makes them anew.
- The cloud stand-in keeps its servers and floating IPs in `$WEFT_E2E/cloud.json`, which goes when a new database is made.
- It stops this checkout's programs, of every profile, as `down.sh` does. A port that something else still holds after five
  seconds, a stack of another checkout for example, is named with its program and what stops it.
- What the database holds is sealed under `$WEFT_E2E/secret-key`. Where Postgres runs and that key is gone, it says how to
  begin with an empty database.

Its last lines say how to sign in to the dashboard (`$W members add octocat`, and reload the page), how to ask the database
(`psql postgres://weft@127.0.0.1:55432/postgres`), and how to get a second team: start it with `WEFT_OPEN_SIGN_UP=1`
(before `tools/e2e/up.sh`, or `tools/factory/stack.sh up --keep-data`), then `unset WEFT_TOKEN; $W login` as another login.

`WEFT_E2E_PROFILE=release` on all of them runs release builds (`cargo build --release -p ...` first), which is how
anything timed is run (flow 22).

Everything lives in `$WEFT_E2E` (`/tmp/weft-e2e` unless set). Tokens are made there, readable by you alone,
and never put on a command line. `FREEZE_MINUTES=1 tools/e2e/up.sh` starts it with previews freezing after
a minute. Postgres runs as the `postgres` user in `/tmp/weft-e2e-pg` (CLAUDE.md, "Known fixes"). Signing in with
GitHub goes to a stand-in (`tools/e2e/github.mjs`) whose page takes any login typed in, so `weft login` and the
dashboard can be signed in to as anyone; a member is added with `$W members add <login>`. When the dashboard
has been built (`pnpm --dir web/dashboard build`), the control plane serves it at `http://127.0.0.1:4700/`.

`WEFT_E2E_ACME=1` (with `WEFT_E2E_HTTPS=1`) points srv_a's router at an ACME stand-in on :14000
(`tools/e2e/acme.mjs`, decision 0101), which proves each name as Let's Encrypt does, an HTTP-01 answer asked of the
router on :8080 or a DNS-01 value asked of the control plane's name server on :5353, and signs with the stack's
throwaway authority; without it the router's directory leads nowhere.

Custom domains are checked (decision 0098) through a DNS stand-in on :5354 (`tools/e2e/dns.mjs`), whose records a
flow makes with `POST :4708/_stand-in/records`, and HTTPS on :8443, where srv_a's router listens with
`WEFT_E2E_HTTPS=1`. `tools/e2e/cert.sh <host>` signs a certificate for a host with the stack's throwaway authority
(`$WEFT_E2E/ca`, which the control plane trusts in place of the system's roots) and starts the router again to serve
it, as its ACME client would have.

## The walk

`tools/walk.sh` is the way to run the flows below that a machine alone can run: it starts the stack from nothing, goes
through the app as people, their agents, their apps' visitors and a browser do. Its verdict is its steps: each says
whether the app did what the step names. `check` then compares every answer with the one recorded for it, which is a
report to read: a difference is a change somebody should have meant, or something of the walk's own that varies (what
else was walked at the time, the day), until #312 has shown that the same code reads the same.

```sh
sudo env "PATH=$PATH" tools/walk.sh steps            # every area, and so without `steps`; exit 0: no step failed, 1: one did, 2: it could not start
sudo env "PATH=$PATH" tools/walk.sh changed          # only the areas a change reaches; `changed --list`, without sudo, only names them
sudo env "PATH=$PATH" tools/walk.sh check            # the same as steps, then what answers otherwise than tools/walk/recorded; 1 for that too
sudo env "PATH=$PATH" WALK_ONLY=shop tools/walk.sh   # one area, or some: WALK_ONLY="shop previews"
sudo env "PATH=$PATH" tools/walk.sh record           # after a change that means to answer otherwise: records them, to read with git diff
tools/walk.sh new v0.1.12 origin/main                # what is new between two commits: what is left to try by hand, then what a step walks
tools/walk.sh calls shop | head -1                   # the recorded calls as lines of JSON, each whole enough to send again
sudo env "PATH=$PATH" WALK_KEEP=1 WALK_ONLY=shop tools/walk.sh; sudo tools/walk.sh --stop   # leaves the stack up to look at, then stops it
sudo env "PATH=$PATH" WALK_TREE=../weft-before WALK_OUT=/tmp/before tools/walk.sh; tools/walk.sh compare /tmp/before target/walk   # two trees
```

It takes fifteen to twenty-five minutes on four processors, by what else they do, one area one to six, and needs root,
`ip` (iproute2) and what `gates` needs for the web. Before it builds or starts anything it looks for the rest itself
(`tools/walk/needs.sh`), and ends in 2 with what mends it: runc, buildah, Postgres, a `pasta` new enough for Weft
(`sudo tools/walk/needs.sh pasta` installs the one a server gets, decision 0202), and, once that is built, a browser that
starts. It takes the Playwright and the browsers this machine has, which `sudo` does not pass on; `NODE_PATH`,
`PLAYWRIGHT_BROWSERS_PATH` or `CHROME_PATH` after `sudo env` names others. A whole walk first
builds what it walks: the four debug binaries, the dashboard and the marketing site, with the `cargo` and `pnpm` on its
path (sudo's own has no `~/.cargo/bin`, so it is given yours), as you where the checkout is yours, so that it stays
yours. One of the areas `WALK_ONLY` names takes what is there, and builds only a marketing site that is missing; build the rest with
`cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli` and
`(cd web && pnpm install --frozen-lockfile && pnpm --dir dashboard build)`. It installs moto in `~/.cache/weft-walk` once, and makes Chrome's image for previews'
screenshots, kept in `~/.cache/weft-walk/images` or the folder `WALK_IMAGES` names (`tools/e2e/chrome-image.sh`; without
it, their steps say so). On a machine shared with other work, `WALK_PATIENCE=3` waits longer before it says something
did not happen. It stops what it started when it ends.

`changed` walks what the difference between this checkout and `origin/main` reaches, committed or not, and first says which
areas and because of which files. Each area names the paths it covers at the top of its own file (`// Covers:`): a folder or
a file, and what is named after it (`src/tls` is `tls_dns.rs` too), `*` for any one folder and `{a,b}` for both. What may
ship and no area covers is named, and walks the core areas, which say `// Core:` and why; so does a change to the walk's own
files or to `tools/e2e/`. Tests, docs and checks walk nothing: with nothing else it says so and exits 0. It builds what it
walks, and is never written down as a whole walk. A clone with no `origin/main` walks every area. `cargo xtask check`
refuses an area that names no path, or one that does not exist: a file that moves takes its area's line with it.

What is new comes with its step: a change with a `Changelog:` note says in one of its own commits which step tries it
(`Walk: <area>: <step>`) or why no machine can (`Not walked: <why>`), and the gates refuse it otherwise. `new` reads those
lines from git alone and lists, a group for each merge, what is left to try by hand before a release: what no machine can,
what says nothing, and what names a step that is gone; then what is walked. It walks nothing and needs no root.

Every night `main` is walked on GitHub's runner (the `walk` job of `.github/workflows/heavy.yml`, decision 0243), and any
branch when asked: `gh api -X POST repos/Weftsh/weft/actions/workflows/heavy.yml/dispatches -f ref=<branch> -f
'inputs[suites]=walk'`. The run's page has the counts, each step that failed, each `known` mark that can go and each step
not run there (`tools/walk/page.mjs`); its artifact `walk` has what every step said, the screens and the stack's logs.

A step that wants something of the app waits for the app's own word of it (`until`): that something was sent, or that a
second has passed, says nothing of a busy machine. A fixed `sleep` stands only where a step looks that something does not
happen, or where the app's own clock is what is walked. An area there is none of in `WALK_ONLY` is refused (exit 2).

`node tools/walk/verdict.mjs part target/walk part.json` writes what anybody may read of a walk, and `verdict.mjs sum
part.json` tells it in a few lines (`--main <steps.txt>`: what fails on `main` too is not held against the change). Two marks
say what that is. An area whose steps may be told says `{ told: true }` where it starts; without it a step is told by its name
alone. A step in such an area that is about who may read, reach or do something, or about what must stay hidden (another
team's things, the server's own files, a secret, a wall around a build), says `{ guarded: true }`, and its name alone is told:
what it heard would show a hole to everybody before it is closed. Read each step for it before an area is `told`, and when in
doubt a step is `guarded`.

Each area is a file in `tools/walk/areas` with projects, people and servers of its own, and its recording a file in
`tools/walk/recorded`: what was sent (a request with its host, headers and body; a command as it is typed) and what came
back, step by step, each step ending in `ok`, `known` (broken on main, and why), or `not-here` with what it would take.
What a run makes up is written as what it is: `<token>`, `rev_<id>`, `<time>`, `<scope>`; servers, webhooks and tokens,
which are listed by ids a run makes up, in the order of what is said of each. No secret reaches a recording:
`node --test tools/walk/*.test.mjs`, which the walk runs first, tries every kind Weft makes, and reads the recordings.
Screens are kept in `target/walk/shots`, at 1280 and 375 wide, to be looked at.

| Area | What it walks | Flows |
| --- | --- | --- |
| `people`, `signin`, `scopes`, `limits`, `billing`, `intake` | signing in, teams, members and tokens; `weft login` in a browser, from this CLI and the one before, and somebody asked onto a team who opens its preview first; what an agent's token reaches; rates, sign-up's rules; the hosted plan, however much is asked at once, against Stripe's stand-in; what one caller may take of the control plane | 17, 21, 75, 76, 140, 185, 194, 196 |
| `site`, `serves`, `kinds`, `bodies`, `links`, `folders` | a static site, what an address serves and what it never does, every kind of build, how much a function is sent and an answer it breaks off, builds that hold links, a folder deployed | 1, 27, 43, 48, 51, 64, 82, 83, 86, 107, 112 |
| `shop`, `freeze`, `held` | a server in production: requests, logs, jobs, crons, commands, metrics, its key; idle apps, and a visitor who leaves as one wakes; connections closed when access is taken back | 2, 30, 33, 34, 36, 71, 73, 87, 189 |
| `previews`, `env`, `laptop` | previews and who is let in, pushes, rollbacks; variables, a move from Vercel; `weft link`, `weft dev` and `weft deploy --folder` on a person's machine | 3, 4, 6, 13, 20, 38, 39, 72, 98, 187 |
| `domains`, `certificates`, `firewall`, `networks` | domains with certificates and their proof, when each is asked for and what stops one; who may ask an app, private projects | 5, 35, 47, 85, 90, 91, 142, 144, 183 |
| `servers`, `failures`, `cutoff`, `meanwhile`, `places`, `ahead`, `promoted`, `drains`, `hygiene` | servers connected, drained, failed and removed, and the mail about it; a control plane that goes away or says what an agent cannot read; what goes on while a server builds; promotions and moves between servers, a visitor asking all the while; how well each is kept | 9, 19, 56, 69, 89, 167, 177, 197 |
| `clouds`, `machines` | servers made in a cloud account, and removed at every moment of their lives, at three providers' stand-ins | 160, 181 |
| `unread` | what a later release left in the database that this one cannot read: it costs the one project that has it, and keeps closed what it guarded; how much a project may hold. Walked last, by itself | 3, 35, 164 |
| `trees`, `walls` | the folders a build and an app write, the disk's floor; what a Dockerfile's build reaches, keeps and leaves | 180, 186 |
| `installs` | the install script, `self-host.sh` and `install.sh` on a server of its own, over the release before, and from releases whose signature is wrong; a Dockerfile built there; an agent moving to the next release | 163, 193 |
| `storage` | a team's own bucket: files, builds kept and taken back | 24, 25, 37 |
| `mcp`, `clients`, `webhooks`, `market`, `abuse`, `tools` | an agent over `weft mcp`, clients that sign in to the control plane's own MCP, a team's webhooks, the marketplace, reports and takedowns, the keyless tools and the API's document | 10, 77, 99, 141 |
| `dashboard`, `buttons`, `website` | every page, form and button, by mouse and by keyboard, and weft.sh | 18, 44, 152, 153, 188 |

`installs` takes a server of its own files, processes and network, which `tools/walk/machine.sh` makes on this machine
(systemd stood in for by `tools/e2e/systemctl`), and two releases to put on it, made once for a tree by
`tools/walk/releases.sh <tree> <folder> [<the four programs of the release before>]` and named with `WALK_RELEASES`;
without them its steps say so. Three addresses of 95.217.0.0/24 stand for public ones: this machine's own for as long
as a walk runs, so that nothing sent to them leaves it.

A whole walk with no step failing, of a commit with nothing uncommitted beside it, writes `tools/walk/recorded/walked`:
the commit walked and git's ids of what may ship of it, on one line; not for another checkout's (`WALK_TREE`). A walk that
passed and could not be written down ends in 1. Two branches that each wrote one conflict there: keep either, and walk
what the merge ships before a release.

A release is walked in one of two ways, and the Release workflow refuses a commit that has neither
(`tools/lib/release-walk.sh`, decisions 0174 and 0237): the suite `walk` passed on exactly its commit, started on the
release's branch as above, or the committed record fits what it ships (`tools/walk/walked.sh`), after a walk of `main`
with `record` whose recordings are merged. The page of the workflow's first job says which, and names the steps the suite
found `known` or `not-here`: what is left to try by hand. A release that cannot wait for a walk is started with a reason
in `unwalked`, which its notes then hold.

What takes another machine, a public name or real time stays a flow run by hand: an install over SSH (11, 41, 42), an
upgrade with the suites' own releases (101, 102), load (103), snapshots (31), edge mode (74), servers evened
out (203).

## What is deployed

The stack is this machine's; what a deploy put live is looked at where it is served:

```sh
pnpm --dir web/site run live              # https://weft.sh and https://app.weft.sh, read only, nobody signed in
pnpm --dir web/site run live <site> [<dashboard>] --out <folder>   # the same look at a build served on this machine
```

It opens every page of the sitemap, an address with no page and the dashboard's first page, on a desktop and on a phone,
and writes a picture of each and a sheet of all of them per width. It exits 1 naming each page that answers with another
status than it should, says an error, misses something of its own, scrolls sideways, shows a button in the browser's own
look or a stretched one, runs words together, or has its header on two lines. `.github/workflows/live.yml` runs it after
every deploy and keeps the pictures 14 days (the run's `live-pictures`); look at them before calling a change to the site
or the dashboard done. Nothing of it is counted: the browser cannot reach the analytics, and a tool's API is asked as
`live-look`, which the control plane answers and does not count (decision 0211).

## The flows

| # | Flow | Last run | Result |
| --- | --- | --- | --- |
| 1 | A static site: deploy, clean URLs, redirects, headers, image optimisation | 2026-12-02 | Pass |
| 2 | A Node server: variables, logs, a cron, a WebSocket | 2026-12-03 | Pass, in containers |
| 3 | A protected preview: refused without sign-in, opened by a bypass token (header and cookie) and a share link | 2026-12-02 | Pass, after two fixes |
| 4 | A second production deploy, rollback and promote, no rebuild; a rollback holds while a build finishes | 2026-12-03 | Pass (decision 0040); rollback and promote again in containers |
| 5 | A custom domain serves production | 2026-12-02 | Pass |
| 6 | A push GitHub signs deploys once; a redelivery deploys nothing; a forged one is refused | 2026-12-02 | Pass |
| 7 | With the control plane down, apps serve and previews stay protected (and `control-plane-down.feature`) | 2026-12-07 | Pass |
| 8 | Restart on Postgres keeps everything; an idle preview freezes and wakes | 2026-12-02 | Pass |
| 9 | A second server: a new app placed by free memory, routed only where it runs | 2026-12-02 | Pass |
| 10 | An agent over MCP with a previews-only token: deploy, retry with the same key, read, refused production | 2026-12-02 | Pass |
| 11 | Connect a server over SSH; the install's preflight says what to change, Ubuntu 22.04, Debian 12 and a systemd older than 254 included, and self-host's says the same | 2026-12-06 | Pass (the install itself needs systemd) |
| 12 | The agent restarts (an upgrade) and every app keeps serving; it freezes and wakes them as before | 2026-12-03 | Pass, in containers (decision 0034), after a fix: a restarted agent refused every freeze and wake |
| 13 | `weft link` and `weft dev` in a checkout | 2026-12-02 | Pass |
| 14 | A server that lost its builds (a new data folder) builds its apps again, from the commits they were deployed at, and one that failed in the next round | 2026-12-02 | Pass, after two fixes (decisions 0036 and 0039) |
| 15 | Replicas: a spike adds them on the same server, light traffic spreads over them, a deploy under load drops nothing, calm removes them one a minute | 2026-12-02 | Pass, after a fix (decision 0035) |
| 16 | A server's own key: the agent it installs builds and serves as that server, and no other; a changed key is refused; keys outlive a restart | 2026-12-02 | Pass (decision 0041) |
| 17 | Two teams on one control plane: each sees and changes only its own projects, tokens, members, servers, cloud accounts and activity log, and its apps go only to its own servers; a name one has is taken for the other; a push deploys both teams' projects of its repository | 2026-12-02 | Pass (decision 0041) |
| 18 | The dashboard: sign in with GitHub, see and make projects (the CLI sees them too), each row saying whether its app is live, building or failed, a taken name refused in words; a project's page: deploy, watch the real agent build it, roll back, promote, a branch that does not exist fails in words; sign out; someone on no team told how to join; variables: set one for production only from the browser, the app gets it on the next deploy, the page and the CLI never show its value, removed after typing its name; domains: one added from the browser is served by the router, and refused once removed; logs: a request's line arrives while the page is open, Pause holds it back, Resume catches up; a browser's agent (WebMCP) sets a variable in one call without seeing its value, and is told to ask a person when it tries to remove one | 2026-12-03 | Pass, after six fixes (an icon, fields misaligned, times read as seconds, "set now", backticks shown as written, a button 2 px off its input) |
| 19 | A cloud account, through a Hetzner stand-in: a refused token, connect, dry-run, servers made up to the limit and no further, disconnecting refused while they run, destroyed, disconnected | 2026-12-03 | Pass |
| 20 | Importing from Vercel, through a Vercel stand-in: a refused token, a project that is not there, one linked to no repository, then a project made with its repository, variables, custom domain and the build command set on Vercel's dashboard, each thing left behind named; deployed, the build runs that command and the app reads the imported variable on its URL and on the domain; the import walks each domain's switch from where DNS points it now (Vercel), and following its steps the domain goes live on Weft | 2026-12-06 | Pass |
| 21 | Open sign-up: someone new signs in on a control plane open to sign-up, gets a team of their own, makes a project, connects a server of their own, and deploys to a live URL served by that server alone; the first team and theirs never see each other's projects, servers or activity; two tabs signing in at once make one team | 2026-12-03 | Pass |
| 22 | Held claims, timed on release builds: from `weft deploy` to served (static, Node), a promote and a rollback at the router, made on this control plane and on a second one sharing its Postgres (also once every Postgres connection was cut), a request's line in `weft logs`; the dashboard's first and later visits on a throttled link, and moving between its pages signed in | 2026-12-03 | Pass (decisions 0042, 0043): 0.08 s, 0.5 s, 0.02 s, 0.02 s, 0.8 s; 336 ms, then 1 KB; a project 130 ms, a tab 100 ms, back 48 ms |
| 23 | A private repository, through Weft's GitHub App: installed by an admin of the account through sign-in, linked to their team alone, refused for a member who is not an admin; builds clone with a token for that one repository that no log keeps; a push from an installation no team linked deploys nothing; uninstalled, a deploy says what to do; the dashboard offers the App's repositories as you type | 2026-12-03 | Pass, after two fixes (a refusal page that led nowhere, a failure that did not say what to do) |
| 24 | Your own bucket, against moto: connect, show without the secret, a bucket that is not there, a bad endpoint, no secret, a piped secret with a prefix, disconnect twice, the probe gone after each check; without `WEFT_STORAGE_PRIVATE_ENDPOINTS`, private addresses refused; the key's policy; the same from the dashboard's Servers page | 2026-12-03 | Pass |
| 25 | Builds kept in the team's bucket: a deploy leaves the build in a moto bucket; the server loses its data folder and the repository is gone, and it serves the app again from the bucket, with its variables, building nothing | 2026-12-03 | Pass |
| 26 | Apps in containers: the shop app as `nobody`, seeing only its own build, held to production's memory, CPU and processes; a preview held to less, raised in place when promoted | 2026-12-03 | Pass, after two fixes (a root folder the app could not read under the agent's umask, Node installed outside `/usr` not found) |
| 27 | A build output with middleware: a redirect, a 401 without a member's cookie, a page given the member's name with the middleware's cookie, a rewrite to a prerendered page, an edge function, a visitor's forged header and function name overruled; the matcher Next.js writes, with a look-ahead, calling the middleware on pages and not on assets; a single-page app's `/((?!api/).*)`; a source that calls itself and a conditional left out and named; a vercel.json route the router cannot compile fails its deploy, production kept | 2026-12-09 | Pass (decisions 0048, 0049, 0117) |
| 28 | Where a server is reached: srv_a says the address it reaches the control plane from, a second agent the address it is given, a name given in its place refused; both in `weft servers list`, its JSON and Postgres | 2026-12-03 | Pass (decision 0050) |
| 29 | App names in DNS: the control plane answers for its domains on :5353; every app's production and preview names resolve to srv_a, a new branch's 42 ms after its deploy is ready; a name nothing runs at is NXDOMAIN, example.com REFUSED; NS and SOA at each domain; bad settings stop it at start. Through a Cloudflare stand-in: every name a DNS-only record with Weft's comment, the owner's record untouched, a stale one removed, a refused token explained. Through Route 53 (moto): each name marked by a TXT record, a stale one removed, a name the owner holds left to them without holding back the rest | 2026-12-03 | Pass (decision 0050) |
| 30 | When each project's apps freeze: `projects update --freeze-previews/--freeze-production` from the CLI and MCP, shown by `projects get`; production allowed to freeze after a minute froze in 75 s and a visitor woke it (200 in 0.17 s); a production with a cron each minute stays on; `never` and `default` reach the router's table; the dashboard's Settings tab says it and changes it, and routers follow in 0.21 s | 2026-12-03 | Pass (decision 0051), after one fix |
| 31 | A frozen app's snapshot: the counter app frozen after a minute idle and woken by a request, keeping its count where the agent can snapshot it (0.14 s), started afresh with a line in its logs where it cannot; a snapshot taken by one agent restored by the next after the whole stack restarts; an agent stopped mid-checkpoint leaves nothing that is restored | 2026-12-03 | Pass (decision 0052), after two fixes found here (Node's io_uring, the cgroup mount on a systemd host); the snapshot path with a scratch build, as this sandbox's root cannot save a `nobody` app |
| 32 | A build's output: a noisy failing build on a branch of `acme/counter` followed live with `weft logs --follow` (its lines arriving a second at a time as it ran), read whole afterwards with `weft deployments logs` from its `$ npm install` on, its newest lines, after a line, as JSON, through the MCP tool `get_build_log` and on its row in the dashboard; a variable's value redacted there; an unknown deployment refused; an earlier build's log still there | 2026-12-03 | Pass (decision 0053), after a fix: a failed deployment's `error` showed a variable's value |
| 33 | What each app did, by the minute: requests through the router counted in its `load.json` within a second, none for a host no app answers; after the agent's turn, `weft metrics` showing them by status class (a preview's refusals as 4xx), p50 and p95, bytes, and the container's CPU and memory, in a minute with no requests too; `--json`, `--deployment` and the MCP tool `get_metrics`; the dashboard's Metrics tab over an hour, six and 24, its bars and table matching the CLI | 2026-12-03 | Pass (decision 0054), after a fix (bars a pixel wide on a phone) |
| 34 | Whether production is up: `counter` checked through the router once a minute (`WEFT_UPTIME_VIA`), up; its container killed with the agent stopped, 502 to a visitor, still up after one failed check and down after two, since the first, with one line in `weft activity`; the agent started again, up at the next check, the outage over after 2 minutes and one line more; `--json` and the MCP tool `get_uptime`; frozen, a check answered by the router without waking it; the dashboard's "Up" and "Down since 21:15" beside production's address | 2026-12-03 | Pass (decision 0055), after three fixes: "1 minute ago" for a check seconds old, an activity line that read badly, and a restarted agent refusing every freeze and wake (flow 12) |
| 35 | Each project's firewall: shop let in one range with one address in it blocked, before its deploy; this machine refused (403) and shop's cron each minute still run through the router with the server's own key (0600, unseen inside the app's container); the router behind a proxy it trusts (`WEFT_TRUSTED_PROXIES`), visitors placed by the rightmost address the proxy did not add, a bad range stopping it at start; a limit of 3 a minute giving the fourth request 429 with `Retry-After: 20` and another address its own; the MCP tool `get_firewall`; each change in `weft activity`; uptime reading the 403 as up; the dashboard's Access tab saying both and changing them | 2026-12-03 | Pass (decision 0056) |
| 36 | Background jobs: a job queued with `weft jobs enqueue` done in 246 ms, the CLI's round trips included, its delivery a line in `weft logs` and the app sent it as `weft-jobs/1.0` with its own key; one the app fails retried after 10 s and dead after its two attempts; one delayed 20 s delivered at 20 s; one queued by the app from inside its container with `WEFT_TOKEN`, which the API refused for another project, a deploy and the variables; past a firewall that refuses this machine; a frozen production woken by one (200 in 408 ms); the app's own enqueue kept out of `weft activity`; the dashboard's Jobs tab, there once a project has queued one; on a production that asks people to sign in, the job still delivered and counted as the server's own request | 2026-12-05 | Pass (decision 0057), after two fixes: details wrapping badly on a phone, and the sign-in gate refusing the server's own requests |
| 37 | Blobs, against moto: refused with how to connect a bucket before one was; a 16-byte file and a 3 MB one put with `weft blobs put`, straight into the bucket at `weft/blobs/<project id>/`; listed by path and under a prefix, as JSON, and another project's none; fetched back byte for byte with `weft blobs get`; a URL from `weft blobs url` opening its file with nothing but itself; a climbing path and a URL meant to last over 7 days refused; a removed blob gone; a previews-only token refused and a production one let in; shop's app keeping a file with its own key from inside its container, and refused for another project and the variables; a preview's key refused; the MCP tools; the activity log naming the operation and route alone | 2026-12-04 | Pass (decision 0058), after a fix: `get` said where it wrote by its absolute path rather than as typed |
| 38 | Who opened the app: shop's preview signed into by octocat in Chromium through the GitHub stand-in, the app checking the router's `x-weft-identity` with the `WEFT_IDENTITY_KEY` it was given and Node's own crypto ("octocat, checked, for 60 s", again on the next request); monalisa refused by the control plane before any grant; a bypass token with a forged header, and production with one and with two, all "nobody"; the key 0600 in the data directory, the JWK alone in the app's environment and nothing of the data directory but its own build inside its container; no log holding a header | 2026-12-04 | Pass (decision 0059) |
| 39 | The access log: shop's preview signed into by octocat in Chromium, monalisa refused at sign-in, a program with no token, one with a bypass token that is not shop's and three with shop's (with `?token=` in the path); each minute in `weft logs shop` from `access` 3 to 6 s after it ended, a line per person or credential and address with its count, monalisa's from the control plane as it happened, no path and nothing for production; a minute kept on disk while the agent was paused and sent within a second of it going on, the file gone; the same lines through `weft mcp`'s `get_logs` and on the dashboard's Logs tab at 1280 and 390 px wide, nothing scrolling sideways | 2026-12-04 | Pass (decision 0059) |
| 40 | Installing the CLI from a release: the four binaries built as a static musl release with `WEFT_VERSION=0.1.0-rc.1` (`weft --version` says it), packed as the Release workflow packs them (packing again gives the same bytes), with `SHA256SUMS` and the version-stamped `install.sh`, served over HTTP; `curl ... install.sh \| sh` installing `weft 0.1.0-rc.1` into `~/.local/bin` and saying it is not on the `PATH`; the archive changed by one byte refused, nothing installed | 2026-12-04 | Pass (decision 0060) |
| 41 | The install script on a server, under a stand-in for systemd (`tools/e2e/systemctl`): with python3 holding port 80, the router given 8081 (8080 being the stack's) and 443, saying which program held 80 and what to forward; the agent and router running as `weft`, the router binding 443 through its ambient capability, the agent telling the router's port to itself and calling in as `0.1.0-rc.1`; installed again with 80 free, the ports kept and both services restarted; a release whose agent archive changed by one byte refused, the installed agent untouched | 2026-12-04 | Pass (decision 0060) |
| 42 | Self-hosting in one command: `curl .../self-host.sh \| bash` on this machine, with the release of flow 40 served on :4799 (the control plane's archive holding the dashboard), a database in the stack's Postgres and the stand-in for systemd; the control plane on 4704 (4700 to 4703 being the stack's and its stand-ins', and it said so) as its own user, the settings 0600 and the token 0600, this server connected to it and installed by its own script and online in 11 s; a first deploy of the static site answering 200 at `hello.127-0-0-1.sslip.io` on port 80; run again with no settings given, the token, the key, the port, the server, two lines of my own and the deployment all kept; a control plane archive changed by one byte refused, nothing replaced and nothing left in /tmp | 2026-12-04 | Pass (decision 0060), after two fixes: the port check let a control plane that was not ours count as free, and the wait took any answer on the port for ours |
| 43 | platform.json: a Node app whose `platform.json` names its web process, a worker, a release command, a rewrite, a header, a cron and two build variables, with a `vercel.json` beside it: deployed, served with the header and the rewrite, the release run before traffic, the worker and the cron running, the `vercel.json` named as not used and never run, the secret-looking variable named in a warning; a misspelt key stops the next deploy, naming that key, and production goes on serving; fixed, it deploys; `weft dev` in the checkout runs its `devCommand` | 2026-12-04 | Pass (decision 0061), after a fix: a misspelt required key was reported as the missing one, not as the misspelling |
| 44 | The whole product from the browser, as a new team: the site's call to action, sign-up with GitHub, a server connected and its agent online, a bucket, a project made and deployed from one form to a live URL, a variable, a protected preview signed into on a router on its own port and refused to someone else, roll back, promote, a domain, logs, metrics, access, settings, a token shown once, the activity log, a cloud account's server made and destroyed, an import from Vercel; a team with no server told to connect one; every page at 1280 and 390 px | 2026-12-04 | Pass, after four fixes (a preview's sign-in that lost the router's port, forms left open beside their answer, a project made but not deployed, a team with no server told to label one) |
| 45 | Builds in containers: `acme/probe`, whose build installs a package from npm and then tries to read the agent's token, `/etc/weft/agent.env`, `/etc/shadow` and the agent's data, deployed on an agent as root and on one as `nobody`; a build that never ends stopped at its limit; the shop built and serving as before | 2026-12-04 | Pass (decision 0062), after a fix: runc in the foreground interleaved a build's output and errors by chance |
| 46 | Removing a server: one installed over SSH removed with `weft servers remove`, Weft taken off it and `/etc/weft`'s self-host files left as they were; its key refused afterwards; one whose SSH is down removed all the same, told to run `weft-uninstall`; one never installed removed through MCP; a server still running apps refused; the same from the dashboard at 1280 and 390 px | 2026-12-04 | Pass (decision 0063), after two fixes (`weft-uninstall` removed all of `/etc/weft`; the dashboard blanked after an install that worked) |
| 47 | A custom domain's DNS record: added through the CLI, MCP and the dashboard, each told the one record to make (a `CNAME` to production's name under a zone's apex, an `A` record for the apex itself), and nothing for a project running nowhere yet; the router answering both; Weft's name server answering production's name and refusing the custom domain | 2026-12-04 | Pass (decision 0064), after a fix found by looking: the dashboard's records did not line up from one domain to the next |
| 48 | A project's production branch: `ledger` made on `acme/counter` with `--production-branch trunk`, trunk live with its production variables and main a preview behind sign-in; the branch moved to main, production moving only on main's next deploy and the main build made as a preview staying one; a previews-only agent token held to the new branch; the same through MCP; `weft dev` naming production's URL on the project's own branch; migration 0034 on the stack's Postgres; a new project given its repository's default branch through Weft's GitHub App, and `main` at once when GitHub is down; the dashboard's Settings tab changing it, and its deploy form offering it, to a production that went live | 2026-12-04 | Pass (decision 0065) |
| 49 | Personal tokens run out: migration 0035 on the stack's Postgres, its backfill replayed on old-style rows (one 200 days old given 30 days, one 10 days old 80); `weft login` saying its token works for 90 days, listed so by the CLI and the dashboard; the token refused with exit 4 once its moment passed, listed as stopped, and `weft login` again making one that works | 2026-12-04 | Pass (decision 0066) |
| 50 | Function time limits: a build output whose functions are held to vercel.json's `maxDuration` or their own `.vc-config.json`'s, through srv_a's router: one that never answers given 504 at 1 s, one in time at 2 s of its 3, one streaming cut off at 1 s, one past its limit that ends later leaving the host answering; the project's logs naming each; a pattern that names no function warned about on the deploy | 2026-12-04 | Pass (decision 0067) |
| 51 | Deploys the project's own rules skip: `acme/skipper`, whose vercel.json turns off `docs/*` and whose ignoreCommand is `git diff --quiet HEAD^ HEAD -- src`, pushed through signed webhooks: its first commit built (no `HEAD^`), a README-only commit skipped with production left on v1, a change to `src` built and went live, a push of `docs/intro` skipped by `git.deploymentEnabled` and deploying nothing when delivered again, and `docs/intro` deployed by hand built; the CLI and the dashboard (desktop and phone) saying what skipped each | 2026-12-04 | Pass (decision 0068) |
| 52 | Agents update themselves: a server installed by its script under the stand-in for systemd, its agent and router 0.2.0 started from `/var/lib/weft/releases/current` as `weft`, releases signed with a key made for the run and served over HTTP; 0.2.1 named, checked, taken, started again and called in on, 0.2.0 kept to go back to; 0.2.2, whose agent will not start, started three times and then put back to 0.2.1 by the watchdog, the rollout halted saying why, 0.2.0 pruned; 0.2.0 taken and then `weft agents halt`, the server back on 0.2.1; 0.2.3, signed with another key, refused with nothing kept and the rollout halted; `weft-uninstall` taking the releases and the watchdog away and leaving `/etc/weft`'s self-host files as they were | 2026-12-04 | Pass (decision 0069), after a fix: two of the agent's threads saving `apps.json` at once could tear it, and one said "cannot keep apps.json" as 0.2.1 started |
| 53 | SSH keys: a server installed with a one-time password and no key added by hand, the password in no log, answer or list; `rotate-key` leaving one new line of Weft's beside the user's own; `revoke-key` taking it off with the agent still online; rotating with no key held printing the command that adds one; with sshd down, rotating refused and revoking forgetting the key and naming the line; a wrong password, none, and one on the command line refused; the same from the dashboard at 1280 and 390 px | 2026-12-05 | Pass (decision 0070), after two fixes found by looking: the row said Weft reached the server with its key before that key was there, and removing a server left Weft's own line in `authorized_keys` |
| 54 | Moving apps off a server: the autoscaler, through the Hetzner stand-in, leaving a server it made alone while a production on it had an apex domain; the domain removed, draining it, moving blog and then shop to the team's own server one at a time as each agent said what it had reached, the server it left forwarding both through their windows, and then destroying it in the cloud | 2026-12-05 | Pass (decision 0071) |
| 55 | A production with an apex domain moved by hand: blog, built on a server Weft made in the Hetzner stand-in with `blog.example` on its address, moved to the team's own server by `weft servers drain`, which said the A record to change; `weft domains list` naming the new address from the booking on; the server it left forwarding `blog.example` alone once the window closed, kept by the autoscaler though the pool was at 8%, and `weft servers destroy` saying the record still pointed there | 2026-12-05 | Pass (decision 0071) |
| 56 | Moving apps between real servers, with requests flowing: a control plane with the Hetzner stand-in, srv_own and a made server as real agents and routers; shop, site and diag drained off the made server one at a time while a client asked for three names every 50 ms; shop.example answering 200 throughout through the forward; the made server destroyed once every move was over; then a later app's record named in the activity log | 2026-12-05 | Pass (decision 0071), after two fixes: a static site's move never said it ran, and only the drain's answer named a record |
| 57 | Stopping a drain: `weft servers undrain` during a move (the move goes on, nothing more is booked), again (not draining), on an unknown server (exit 5); the dashboard's "Stop draining" as octocat at desktop and phone widths; `undrain_server` over `weft mcp` | 2026-12-05 | Pass (decision 0071) |
| 58 | Membership read again on a refresh: monalisa and octocat of GitHub's acme opening a preview that lets acme in, in Chromium through a GitHub stand-in; grants running out an hour after GitHub was read; at 59 min both let in without GitHub; monalisa dropped from acme on GitHub; at 61 min both sent through GitHub, monalisa refused and octocat let in again; their first control-plane sessions ended by the new ones; the refusal in the access log | 2026-12-05 | Pass (decision 0072) |
| 59 | The server limit, what it costs, and raising it: a Hetzner account connected through the cloud stand-in with its price; the autoscaler's entry near the limit, written once; the list near and at the limit; a limit below the servers kept refused (CLI, MCP, connecting again); raised by the CLI, by MCP and by one click on the Servers page at desktop and phone widths; the price and limit kept in Postgres (migration 43) | 2026-12-05 | Pass (decision 0073) |
| 60 | An app's port taken by another program: shop served from its container, its socket held by a pid in its cgroup; slow's `PORT` taken by a stranger before slow listened, the agent seeing the socket was not slow's and starting it on another port, every request through the router answered by slow and none by the stranger | 2026-12-05 | Pass |
| 61 | An offline server is told once: two control planes on one Postgres (migration 44), srv_p's agent stopped with SIGSTOP; the team told once in the activity log that it went offline, its app still served through the router, a deploy waiting, the Servers page saying what offline means at desktop and phone widths; the agent resumed, the team told once it is back, the waiting deploy built | 2026-12-05 | Pass (decision 0074) |
| 62 | A Next.js app: the real Next.js 15.5 with no deploy config, built in a container and served through the router: a page, a route handler, an ISR page rendered again in its container, `/_next/image` answering WebP from its cache, then frozen after a minute idle and woken by the next request | 2026-12-05 | Pass (decision 0075) |
| 63 | An app's port closed to all but its server: this tree's agent and router as release 0.3.0 installed by the real install script under the systemd stand-in, `weft-firewall` loaded before the agent; a Node app listening on every address answered on the server's own address only while the rules were off, the router and `127.0.0.1` always; a reinstall left one set of rules and the app serving; `weft-uninstall` took the rules off | 2026-12-05 | Pass (decision 0076) |
| 64 | An app built from its Dockerfile: acme/box (node:22-alpine, an `ARG`, a `RUN chown`, `EXPOSE 3000`) built with buildah and run in runc behind pasta, by an agent run as an ordinary user, then as root, then installed by the real install script as `weft`; the build argument baked in, port 3000 reached through the router, no agent token or server folder inside, the control plane out of reach, redeploys with every request answered, frozen and woken, and `weft-uninstall` taking the user and its subordinate ids | 2026-12-22 | Pass (decisions 0077, 0220) |
| 65 | Apps held to their limits by an agent that is not root: as `wefttry` on this sandbox's cgroup v1, the agent saying why its apps and builds hold no limits and still serving acme/box from its container (200); as root, each held to its limits; the cgroup systemd hands an installed agent checked by the runc adapter's tests on CI | 2026-12-05 | Pass (decision 0078) |
| 66 | The build cache, with the real Next.js app of flow 62: the first build started from nothing and kept npm's downloads (168 MB) and `.next/cache` (48 MB); the next put `.next/cache` back and installed in 6 s against 8; a preview started from a copy of production's, a build with `VERCEL_FORCE_NO_BUILD_CACHE=1` from nothing; with a moto bucket, what each build kept reached it a second after the build, and a server with no cache took production's from it for a production build and for a preview | 2026-12-05 | Pass (decision 0079) |
| 67 | What's running: acme/jobsy's web process, worker and cron, from its `platform.json`, listed under its build by the CLI, `--json` and MCP's `list_deployments`, and on the dashboard's production row with its background jobs; a branch whose `platform.json` gives `processes.web` a number failing its build in words | 2026-12-05 | Pass, after a fix found by looking (a cron's schedule broke across two lines on a phone) |
| 68 | Advanced, closed until it is wanted: New project asking for a name and a repository alone, its root directory and production branch under a closed Advanced, side by side at 1280 px and stacked at 390 px; a project made with `feature` as its production branch built there; Deploy a branch with its commit under Advanced; every other form looked at on a phone | 2026-12-05 | Pass, after a fix (Deploy came before Commit on a phone) |
| 69 | Diagnosing srv_nx: what it takes, its memory, its apps and its storage, and a bundle for support with `--json` that holds none of three secrets searched for by value; MCP's `diagnose_server`; the dashboard's Diagnose saving the same bundle as a file | 2026-12-05 | Pass, after a fix found by looking (the button was drawn larger than its neighbours) |
| 70 | Writes to local disk: acme/notes' SQLite file and guestbook counted by the agent and shown by the CLI, MCP's `list_deployments` and the dashboard's Deployments tab with where such files belong; jobsy saying nothing; the Storage section with no bucket | 2026-12-05 | Pass, after a fix (a build no command ran in stayed root's, so the app could not write to its own folder) |
| 71 | A one-off command: `weft run` against acme/notes in production on srv_nx, in a runc container seeing only a throwaway copy of the build (no other build, key or run of the agent's), as `nobody`, with the app's variables redacted and no `PORT`; its own exit code (3) back to the shell; `rm` in a run leaving the app serving and the next run's copy whole; lines in `weft logs` as `run:<id>`; `--json`, `--detach`, `weft runs get`, MCP's `run_command` and `get_run`; a previews token refused (exit 4); the agent paused with SIGSTOP mid-run, the run read as failed 31 s later, its late report refused; then against acme/box, built from its Dockerfile: in `/app` in a copy of its image (its Alpine and node, its `PATH`), as `nobody`, changing its copy freely with none of the server's folders, exit 5 back, the app still serving | 2026-12-05 | Pass (decision 0083) |
| 72 | A pull request's smoke test and screenshot: shop's `feature/login` preview checked seconds after it was ready (`GET /` 200), its screenshot taken by Chrome in a container and linked from the pull request's one comment and from `weft deployments list`; production not checked | 2026-12-05 | Pass, after a fix (a screenshot Chrome could not take in 60 s now says so) |
| 73 | The whole log: acme/chatter's 7,019 lines read from srv_a over a link good for five minutes, oldest first, a variable's value redacted; the link refused when changed, on another host and after five minutes; MCP's `get_whole_log`; the dashboard's Whole log button at 1280 and 390 px | 2026-12-05 | Pass |
| 74 | Edge mode: the Hetzner stand-in's floating address on two servers' real agents and routers, every app answering at it; HTTPS for site through the holder passed on whole to the server running it (site's own certificate, 200), a visitor site's firewall blocks refused there (403) by the address the PROXY header named, and a PROXY header from anyone but an edge server closed; port 80 through the holder sent on; the dashboard's Edge address section off, on and turned off at 1280 and 390 px, and refused with too few servers; disconnecting the account refused while it holds the address | 2026-12-06 | Pass |
| 75 | The hosted plan: `weft billing` free until the first app is live, then deploys waiting for a card (exit 8) from the CLI and the dashboard's Deploy, whose refusal links to the Plan tab; paying at the Stripe stand-in's checkout and back on the Plan tab with the plan on before Stripe's webhook arrived; a deploy then built; a payment failing and the plan cancelled in Stripe's portal, each once in the activity, the lapsed plan refusing new deploys while production kept serving; the Plan tab at 1280 and 390 px, light and dark | 2026-12-06 | Pass |
| 76 | Abuse controls: two projects a day, the third refused with exit 9 and `rate_limited` from the CLI, `weft mcp` and the dashboard's New project, a refused name giving its slot back; one server a day, still refused after the first was removed; `weft login` and the dashboard telling a GitHub account an hour old how long to wait, then signing it in once a team added it; each team with an allowance of its own; at 1280 and 390 px, light and dark | 2026-12-06 | Pass |
| 77 | Reports, the reputation check and takedowns: reports at `/report` from the form and as JSON, refused for an address not served here or not a web address; the Web Risk stand-in's listing taking site down (its name gone from DNS, deploys refused, the router answering 404) and `weft abuse restore` bringing it back; the dashboard's taken-down row and page; weft.sh's footer linking to `/report`; at 1280 and 390 px, light and dark | 2026-12-06 | Pass |
| 78 | Runtimes from Weft: acme/runtime (engines.node 20.x, pnpm@9.15.0) built and run in runc by an agent with no Node on its `PATH`, on Node 20.20.2 and pnpm 9.15.0 fetched from nodejs.org and the npm registry, then kept; `weft run` on the same; `weft deployments list` and the dashboard's What it runs saying "runs on Node 20.20.2 with pnpm 9.15.0"; a rebuild of production's revision on the Node it was built on while the mirror the agent was given published a newer 20.x | 2026-12-06 | Pass |
| 79 | Pull request comments from each team's installation of the GitHub App: no WEFT_GITHUB_TOKEN, the App installed on acme for shop and site; shop's `feature/login` pushed through installation 1 and pull request #7 commented once, as `weft-e2e[bot]`, with a token for acme/shop that writes pull requests (and reads no code), edited as the build finished; counter, from acme/counter, which the installation did not cover, commented nothing, the log saying why; started again with WEFT_GITHUB_TOKEN, counter's comment written by the operator's token and shop's still by the App; the installation widened to counter, the App writing its own comment and editing it from then on, the operator's left as it was; no token in any log | 2026-12-06 | Pass (decision 0092) |
| 80 | A busy server adds a server in DigitalOcean, and its busiest app moves there: srv_own's one processor kept at 93% by two real apps (hot and warm, each burning CPU in runc) for three minutes; the autoscaler adding a server in the DigitalOcean stand-in, saying why; that server's real agent and router coming online with two processors; after the cooldown, hot moved there while srv_own's router forwarded its requests, warm left where it was, and both servers then under 35%, so nothing more was done | 2026-12-06 | Pass (decision 0093) |
| 81 | Builds on a build server, handed over in the team's bucket: srv_app labelled prod,preview and srv_build build, a moto bucket; a deploy built on srv_build, kept in the bucket and served by srv_app, which built nothing, with the build server's warning on the deployment; a failing build failed the deploy naming srv_build; a preview built ahead and smoke-tested on srv_app; with srv_build's agent stopped, srv_app built the next deploy itself once srv_build counted as offline | 2026-12-06 | Pass (decision 0094) |
| 82 | Crons that run a command: a platform.json app with three command crons and a Procfile app with a `cron-digest` process, on a real agent that runs builds in runc; each minute's tick printed with production's variables and "exited with code 0"; a 100-second cron skipped the next minute because its last run was still going, then said "exited with code 0 after 100 s"; a cron that removed `server.py` from its copy exited with code 3 and production served on; the Procfile's cron ran each minute; `weft deployments list` named each cron's command; an agent stopped mid-run left a copy that the next agent removed as it started | 2026-12-06 | Pass (decision 0095) |
| 83 | Deploy from a folder: a folder of four files plus a `.env` and `node_modules`, deployed with `weft deploy --folder .` to production and as a preview, without a bucket (held by the control plane, gone once built) and with a moto bucket (sent by its signed URL alone, gone once built, the build kept there); a project rooted at `apps/web` deployed from a folder that lacks it; an upload never sent refused; another archive of the same size sent to the same URL refused by the server that fetched it, production serving on; an upload whose folder entry says 0377 unpacked 0755 | 2026-12-09 | Pass (decisions 0096, 0117) |
| 84 | Which apps run, idle and sleep, and how many more fit: a production and a preview deployed from a folder to one real agent and router, the preview set to freeze after 3 idle minutes; the preview, opened once, read running, then "idle for 1 minute: freezes in 2 unless someone opens it", then "frozen: the next visit wakes it", and running again once opened, in `weft deployments list`, `--json` and MCP; `weft servers list` said "1 running, 1 frozen; room for 6 more productions or 13 more projects' previews"; three minutes after its agent stopped, neither said anything of the apps; the dashboard's rows said the same | 2026-12-06 | Pass (decision 0097) |
| 85 | Where each custom domain stands: shop's domains checked by the control plane through a DNS stand-in (`tools/e2e/dns.mjs`) and HTTPS on the router's :8443, against a throwaway authority; one with no record `waiting`, one at Vercel `elsewhere` naming Vercel, one pointed at production `certificate` until its certificate was served, then `live` (and a visitor's HTTPS 200), one at 10.0.0.7 and 169.254.169.254 `elsewhere` and never connected to, one DNS failed for `unchecked`, one under `.example` `http`, and one whose A record reaches production with no certificate for it; the same in `weft domains add`, `list`, `--json` and MCP's `list_domains`, and as badges on the dashboard's Domains tab; each check kept 20 s | 2026-12-06 | Pass (decision 0098), after a fix: Weft's own router refuses a name it has no certificate for with the alert `AccessDenied`, which the probe printed raw |
| 86 | A project's own build settings: `acme/plain`, a repository holding only a README, built by the project's build command into its output directory and served by the router; the build command changed and deployed again, served the new page; `acme/site`, whose vercel.json names `public`, built with the project's build command (which vercel.json leaves unset) and served from `public`, its deployment warning that vercel.json's outputDirectory passes over the project's `nowhere`; `weft dev` refused a README-only folder until the project had a dev command, then ran it; the dashboard's Settings tab changed them and the next deploy served what it set, and its Vercel import named the build command it carried | 2026-12-06 | Pass (decision 0098) |
| 87 | Full metrics from the router: shop6's requests counted by srv_a's router, ids made `:id` and a token in a query never kept; `weft metrics --full` in text and `--json`, the link through the router (GET, HEAD, POST, CORS) and every grant it must refuse; the minutes written to the server's disk and read back after a restart; MCP's `get_full_metrics`; the dashboard's 7 and 14 days, busiest routes and slowest requests, read from the router by the browser over TLS | 2026-12-07 | Pass |
| 88 | The router restarted under traffic: SIGTERM with five two-second requests in flight, each answered; a script sending shop6 a request every 0.2 s while only the router restarts three times, the control plane's minutes and the router's own kept minutes both equal to what was answered | 2026-12-07 | Pass, after two fixes: a restarted router's minutes lost in the control plane (flow 87), and SIGTERM cutting every request in flight |
| 89 | Alerts by email: an address named on the Team page's Alerts tab and with `weft alerts add`, mailed a link through the SMTP stand-in, confirmed only by pressing Confirm; the agent stopped and started again, each alert mailed to the confirmed address once, a refused mail tried again; MCP lists it; removed twice | 2026-12-07 | Pass |
| 90 | Certificates over ACME: the router, pointed at the ACME stand-in, proves the previews wildcard by DNS-01 through its agent and every other host by HTTP-01; previews served with the wildcard, nothing asked again after a restart; an account kept at another authority replaced | 2026-12-07 | Pass, after two fixes |
| 91 | Cloudflare in front: `weft firewall cloudflare shop on` (and MCP's `set_cloudflare_in_front`); www.shop.example then answers only requests reaching Weft from Cloudflare's addresses (403 "served through Cloudflare" to anyone else), Cloudflare's `CF-Connecting-IP` believed for the project's blocks, ignored on shop.weft.localhost; `firewall show` and `--json` say so; off answers everyone again; `orange` refused; a domain at Cloudflare's addresses read `cloudflare` in the CLI, `--json`, MCP and the Domains tab ("Through Cloudflare"), first with production's missing certificate named, then, once the router had one, saying production serves a valid certificate for it; in the dashboard, the Domains tab offered "Put Cloudflare in front" while it was off, and the Access tab's Cloudflare row turned it on and off, the router refusing 127.0.0.1 for www.shopcf.com within half a second of each press | 2026-12-07 | Pass (decision 0102) |
| 92 | The servers on jemalloc, with nothing blocking a request thread (decision 0103): the stack rebuilt and restarted, all three binaries linking jemalloc; 30 slow requests to shop answered 200 by four replicas, then 12 in flight held three to each; shop deployed twice under a request every 20 ms, 415 answers through the second deploy, all 200 (152 from v2, then 263 from v3); a folder holding a 4 MB file deployed with no bucket and served; `load.json` rewritten every second; flow 91 run again and read the same | 2026-12-07 | Pass (decision 0103) |
| 93 | weft.sh's docs (decision 0104): the site built, /docs, /docs/guide and /docs/self-hosting in Chrome at 1280 and 390 px with nothing scrolling sideways and nothing failing to load; a reader's walk on a phone from the home page's Docs through the guide, a section from its list, self-hosting from its first paragraph and on to /docs#quick-start; each guide as Markdown with its links sent to the site, both listed in llms.txt; Lighthouse 100 on all three pages | 2026-12-07 | Pass (decision 0104) |
| 94 | The app SDK, `@weftsh/app` (decision 0105): an app installed from the package as `pnpm pack` makes it (its types built, its licence beside it), deployed with a moto bucket; a file kept, read back, listed under a prefix with its size, opened by a link the SDK made and removed, each through the router in 10 to 54 ms, the file in the bucket under the project's id with its content type; another project's blobs refused with the API's reason; a job the app queued, and one delayed 5 s, delivered "by Weft"; a POST with a made-up key and one with none answered 401 by `jobs.isFromWeft`; with the bucket disconnected, a `WeftError` naming `weft storage connect`; no log holding a signed URL or an app key; the same under Bun | 2026-12-07 | Pass (decision 0105) |
| 95 | Image and page caches in the team's bucket (decision 0106): with a moto bucket, a Next.js 15 app's optimised image and a page it rendered again, and the router's optimised image of a static site, in the bucket a minute later, none of the build's prerendered pages with them; the server's disk wiped and the stack started again: both builds and their caches taken from the bucket before the apps started, the router's image on disk before any request, Next.js serving its image from the restored cache and, first, the page as it was last rendered before the wipe; the images Next.js then replaced gone from the bucket at the next pass, after a fix; no log holding a signed URL or an app key | 2026-12-07 | Pass, after a fix |
| 96 | Apps and builds under gVisor (decision 0107), each in a network of its own: as root on `up.sh`'s stack, the agent restarted with `WEFT_RUNTIME=gvisor` (runsc 20261207.2, systrap) took the runc apps over and served `front` and `site` (200); inside `shop`, gVisor's kernel (4.19.0), uid 65534, its own port reached and `front`'s, the router's, the control plane's and Postgres's refused, `front.internal` and `site.internal` 200 (and `shop.internal` from `front`); `weft deploy shop` built under gVisor and ran, no build container left. As an agent not root (`wefttry`, held to no limits on cgroup v1, as it said): `shop` and `front` in one network, each 200 through its router, each reaching only its own port and the other by name, uid 0 with no capabilities, its files `wefttry`'s on the server | 2026-12-10 | Pass (decision 0107) |
| 97 | A server Weft makes is locked down (decision 0108): `weft servers create hetzner` through a stand-in that keeps the user data; its first boot's firewall and lockdown run in a network namespace standing in for the new server: the app ports' table and `weft_lockdown` loaded, 22, 80 and 443 answering from outside and an app port, Postgres's and 9100 not, the app port answering on the server's own loopback; sshd taking the drop-in over the host's real file (no passwords, root by key, three tries), apt reading daily upgrades and no restart, the first updates started; a connected server's script with none of it but `weft-uninstall`'s line | 2026-12-07 | Pass (decision 0108) |
| 98 | A change to a variable deploys again what runs (decision 0109): `env set` on shop with production and the preview of feature/login live deployed both again at their commits, each serving the new value 6.9 s later; a preview-only change rebuilt the preview alone; `--no-redeploy` and a dry run made no deployment, the dry run listing both; `env unset` rebuilt both, which then read the variable as unset; a folder's deploy kept, with why; `--json` naming the new deployment; the dashboard's Variables tab saying what it deployed again at 1280 and 390 px, nothing scrolling sideways, and the badge gone once production's new deploy was live; MCP's `set_env` dry run and `unset_env` with `no_redeploy` | 2026-12-07 | Pass, after a fix |
| 99 | The API answers as its OpenAPI document says (decision 0110): the document served at `/v1/openapi.json` the same bytes as `docs/openapi.json` and valid OpenAPI 3.1, and 31 calls' answers, two refusals among them, each fitting its operation's schema under Python's `jsonschema` | 2026-12-07 | Pass |
| 100 | What the control plane reaches (decision 0111): with Stripe's and Vercel's API pointed at a stand-in that redirects every request elsewhere, the Stripe check at start and `weft import vercel` each reported the 302 and nothing reached the other host; a server at 127.0.0.1 refused over SSH ("not at a public address") with no connection in the sshd's log, then reached and signed in to with `WEFT_SSH_PRIVATE_ADDRESSES=1`; started on Postgres with passwords in its database and mail URLs and a Cloudflare token, the control plane logged the eleven hosts it reaches and the four kinds of address teams name, and none of its five secrets | 2026-12-07 | Pass |
| 101 | The router moves to the next release (decision 0115): the e2e stack's router started from a releases folder on :8080 and :8443, `current` moved to the next release under four visitors' requests to shop, site and appsdk; 17,309 answered and none refused, both sockets held by the new process running the new release, the old one gone, and the minute's count 17,315 (the load and six checks, each once); a release that exits left the router serving; going back under load, 11,452 answered and none refused; a frozen preview woken through the router two handovers on | 2026-12-07 | Pass, after a fix |
| 102 | The upgrade test (decision 0116): 07d2d2e, 2ebeafb and this tree built as signed releases; Weft installed at the first, its agent taking each next release itself from the control plane that names it, each control plane started beside the one before (which still answered, wrote, and started again on the migrated database); 34,367 visitors to each app answered and none not, through two upgrades; from 2ebeafb alone, its router handed over as well, 16,802 and 16,804 answered and none not | 2026-12-07 | Pass, after a fix to the test |
| 103 | The PRD's targets under load (decision 0118): `tools/load-test.sh`, this tree built as a release, a control plane, an agent and a router on :4770 and :8170, a static site and nine apps deployed through the CLI; an app asked directly and through the router, 2000 requests one at a time and 2000 sixteen at a time, overhead at the 95th percentile 0.16 ms and 0.71 ms, the static site 0.29 ms; the shop set to freeze after a minute and fifty visitors at once each time it froze, three times, all 150 answered by the app, 817 ms at the 95th percentile (a cold start); the agent's peak 11 MB, the router's 16 MB | 2026-12-07 | Pass, after two fixes in the router: Nagle's algorithm held a proxied body behind the visitor's delayed acknowledgement (41 ms at the 95th percentile), and requests a wake let go together could be handed upstreams from before it, no replica (503) or the one stopped as it froze (502) |
| 104 | pnpm from 12 (decision 0090): acme/pnpm12, `packageManager: pnpm@12.26.0`, built in runc on pnpm 12.26.0 fetched from the npm registry with its program for the server, `@pnpm/exe.linux-x64`, put in place of the package's four placeholders; `pnpm install`, the build, the app's own `pnpm --version` and `pn --version`, and `weft run`'s `pnpx --version` all on 12.26.0; a pnpm kept without its program, as a server kept one before, fetched again on the next deploy, and kept after | 2026-12-08 | Pass |
| 105 | A package manager a command runs (decision 0090): acme/monoapp, with no lockfile and no `packageManager`, its `vercel.json` running `pnpm install` and `pnpm run build`, built in runc on pnpm 12.26.0, the registry's latest; the page it built says pnpm/12.26.0 ran it | 2026-12-08 | Pass |
| 106 | An agent that is not root, through the runtime service (decision 0132): the service as root, the agent and the router as `ubuntu`; a Procfile app in a container of the service's, root's, held to its limits; frozen and woken (started afresh, as this sandbox's root cannot snapshot); the agent restarted with the app untouched. Then the service moving to each release the agent moves to: built as 0.0.1 from its own copy, the agent's link moved to 0.0.2 and then 0.0.3, each fetched and checked by the service itself, the copy before removed, the app's process the same throughout and the agent saying nothing of the restart (after a fix); the agent's link back to 0.0.2 left the service on 0.0.3, and a 0.0.4 signed with another key was refused | 2026-12-08 | Pass, after a fix |
| 107 | An app in a folder of a workspace (decision 0090): acme/workspace, a pnpm workspace whose root `package.json` names pnpm 12.26.0 and whose `apps/web` depends on `@acme/greeting` through `workspace:*`, deployed with `--root-directory apps/web`. Before the fix it failed on `npm install` ("Unsupported URL Type workspace:"); after, it built with `pnpm install` on pnpm 12.26.0 and serves the workspace package's greeting | 2026-12-08 | Pass, after a fix |
| 108 | Which pnpm, by its lockfile (decision 0090): acme/pnpmlock, a `pnpm-lock.yaml` at '9.0' and no `packageManager`, depending on esbuild, whose install script nobody approved. Before the fix it took pnpm 12.26.0, the registry's latest, which stopped with `ERR_PNPM_IGNORED_BUILDS`; after, it fetched pnpm 10.34.9 by pnpm's `latest-10` dist-tag, which skipped the script with a warning, and the page it built says pnpm/10.34.9 ran it. acme/workspace, which names pnpm 12.26.0, still built on 12.26.0 | 2026-12-08 | Pass, after a fix |
| 109 | A server made for Vercel, with no start script (decision 0133): acme/vexpress (Express 5, `src/index.ts` exporting its app, `public/logo.txt`), acme/vhono, acme/vlisten (an `index.js` that only calls `listen(3000)`) and acme/vplain (a `server.js` with no dependencies), none with a `start` script, a lockfile or a config file, each run as `node .weft/server-host.mjs <entry>` and answering through the router, on the port Weft gave it; acme/vlink, whose `.weft` is a link out of the build, failed with what was refused and nothing written where it led | 2026-12-08 | Pass, after a fix |
| 110 | A server made for Vercel that asks for Bun (decision 0134): acme/vbun, Elysia that only calls `listen`, with `bunVersion` `1.x` and npm, run as `bun .weft/server-host.mjs src/index.ts` on Bun 1.4.5 fetched from the npm registry beside npm, answering on Weft's port as `nobody`; acme/vbunnode, Express with `engines.node` `22.x`, kept on Node 22 with the warning on `bunVersion` | 2026-12-08 | Pass |
| 111 | A Nitro server (decision 0134): acme/vnitro, `nitropack` 2.14.0 and its own `nitro.config.ts`, no deploy config, built by its `nitro build` script and run as Nitro's server on Node; acme/vnitrobun, the same with `bunVersion` `1.x`, run as `bun .output/server/index.mjs` on Bun 1.4.5; each answering its routes, its `public` file and Weft's port through the router, its preview 401 | 2026-12-08 | Pass |
| 112 | Functions in `api/` (decision 0135): acme/vapi's Node functions at their paths, with and without their extension, a dynamic segment, a rewrite to one, Vercel's helpers, web handlers and a time limit, `/api/_lib` and every function's source answered 404 (the old build's too, on the new router); acme/vviteapi's Vite page fetching its function, in Chromium at desktop and phone widths | 2026-12-08 | Pass |
| 113 | Functions in `api/` beside a server made for Vercel (decision 0136): acme/vexpapi, Express in TypeScript on Node, and acme/vbunapi, Elysia on Bun 1.4.5 (which reloads its `Bun.serve` with its own `fetch`), each function answering its path from the server's own process (one pid), the server every other path, its own `/api` route 404 as on Vercel, `public/` served and no source; a visitor's `x-weft-function` header dropped; the preview 401 | 2026-12-08 | Pass, after a fix (Elysia's reload took the functions' requests) |
| 114 | Functions in `api/` beside a framework's own server (decision 0137): acme/vnextapi, Next.js 15.5.4 started by `npm run start`, whose own `/api/own` still answers; acme/vnitro and acme/vnitrobun, Nitro on Node and on Bun 1.4.5; acme/vkitapi, SvelteKit's adapter-node; each function answering its path from the framework's own process (one pid), with and without its extension, the rest of `/api` 404 beside Nitro and SvelteKit as on Vercel, a visitor's `x-weft-function` header dropped, the preview 401 | 2026-12-08 | Pass |
| 115 | Builds see Vercel's variables (decision 0138): acme/venv's build command writing what it saw, `VERCEL=1 CI=1 VERCEL_ENV=production github acme/venv@main <sha>`, the project's `CI=0` winning until it is unset, and `VERCEL_ENV=preview` on `feature/login`; acme/vkitauto, SvelteKit on `adapter-auto` 6 alone, built as Vercel's output on Node 26.14.0 and served from it, its root and a post rendered on request; acme/vnitro, vnitrobun and vnextapi still their own servers with their `api/` functions, Nitro's preset `node-server`; acme/vnitrovc, Nitro whose config names `vercel`, served from its `__fallback` function | 2026-12-08 | Pass, after a fix (a root rendered on request answered 404) |
| 116 | Nitro and Nuxt builds are not told they are on Vercel (decision 0138): acme/vnuxtimg, Nuxt 3.17.7 with `@nuxt/image` 1.11.0's default provider, its `<NuxtImg>` asking for `/_ipx/w_40/dot.png`, answered 40×40 by its own server; acme/vnitro's build writing what it saw, `VERCEL` and `VERCEL_ENV` unset and `VERCEL_TARGET_ENV=production CI=1` with the `VERCEL_GIT_*` ones, Nitro's preset `node-server` and its `api/` function answering; the project's own `VERCEL=1` building Vercel's output, served as one, until it is unset; acme/venv's `VERCEL_TARGET_ENV`, `production` and `preview`; acme/vnitrovc still Vercel's output | 2026-12-08 | Pass, after a fix (`@nuxt/image` asked for `/_vercel/image`, a 404, once builds saw `VERCEL=1`) |
| 117 | A deploy's URLs and ids at build and run time (decision 0139): acme/venv's build writing `VERCEL_URL` and `VERCEL_BRANCH_URL` as `main--venv.preview.weft.localhost`, `VERCEL_PROJECT_PRODUCTION_URL` as its platform name and then `venv.example`, the shorter of two custom domains, and its project and revision ids, with no previous commit; a signed push's `ignoreCommand` told `VERCEL_GIT_PREVIOUS_SHA`, the commit main last went live with; acme/vnextapi (Next.js 15.5.4) naming `https://vnextapi.weft.localhost/og.png` in a prerendered page and a page rendered on request, which shows `VERCEL=1`, no `CI`, `VERCEL_ENV=production` and its URLs, ids and commit, and the project's own `VERCEL_PROJECT_PRODUCTION_URL` winning at both; `weft run` seeing them, its log hiding only the value the project set; Nuxt with `@nuxt/image` given `VERCEL` at run time, its image still served; acme/vbox, from a Dockerfile, told none of them | 2026-12-08 | Pass (decision 0139) |
| 118 | A framework's build sees Vercel's variables under its prefix (decision 0140): acme/vnextapi (Next.js 15.5.4) given a client component that shows `NEXT_PUBLIC_VERCEL_URL`, `_ENV`, `_PROJECT_PRODUCTION_URL` and `_GIT_COMMIT_REF`, the page naming the branch's address, the project's own `NEXT_PUBLIC_VERCEL_ENV` kept over the copy and the production URL copied from the project's own value, the address inlined in the page's browser chunk, and the running server holding no copies; Nuxt with `@nuxt/image` built again beside its `NUXT_ENV_` copies, its image still served by ipx | 2026-12-08 | Pass (decision 0140) |
| 119 | A deploy is told what its commit says and who made it (decision 0141): acme/venv's `ignoreCommand` reading `VERCEL_GIT_COMMIT_MESSAGE`, a push saying "Fix a typo [skip deploy]" skipped and the next one, with a body line and an author named "Zoë Ångström", built with its whole message and author written by its build; acme/vnextapi (Next.js 15.5.4) showing the author and first line on a page rendered on request, its client component the author under `NEXT_PUBLIC_`, inlined in the browser chunk; `weft run` seeing both | 2026-12-08 | Pass (decision 0141) |
| 120 | A deploy is told GitHub's ids (decision 0142): acme/ghids, a Node server whose build writes and whose app answers `VERCEL_GIT_REPO_ID`, `VERCEL_GIT_COMMIT_AUTHOR_LOGIN` and `VERCEL_GIT_PULL_REQUEST_ID`, with an `ignoreCommand` that builds a branch only when a pull request is open from it; pushes carrying the repository's id and the author's login, pull request #12 open on the GitHub stand-in, found once the team's installation of Weft's GitHub App covered the repository; `weft run`, a variable change, a deploy by hand and a login not in GitHub's shape | 2026-12-08 | Pass (decision 0142) |
| 121 | A Hydrogen 2 storefront runs its Oxygen worker as on Vercel (decision 0143): acme/hydro, `@shopify/remix-oxygen` among its dependencies, served by its worker with no cache and Shopify's demo store, warning of both defaults; `PUBLIC_STORE_DOMAIN` set, it answers with that store and warns of `SESSION_SECRET` alone | 2026-12-08 | Pass |
| 122 | A deploy file's `env` is the running app's and its `build.env` the build's (decision 0144): acme/envsplit, a Node server whose `vercel.json` names `GREETING` and `STAGE` in `env` and `BUILD_ONLY` in `build.env`, its build writing what it saw; the app saw `env` and not `build.env`, the build `build.env` and not `env`; `weft env set` of `GREETING` deployed again and the project's value won, `STAGE` kept; `weft run` and `weft dev` in a linked checkout saw the same | 2026-12-08 | Pass |
| 123 | A server made for Vercel has the `public` its build writes served before it (decision 0133): acme/vpubbuilt, Express 5 from the registry, `index.js` exporting its app and no `public` in the checkout, its build writing `public/logo.txt`; the router served the file and the app answered `/hi`; acme/vhono, with no `public` at all, deployed again and answered `/` and `/api/world` through its app; acme/vexpress's committed `public/logo.txt` still served | 2026-12-08 | Pass |
| 127 | A page an ISR function renders is kept as on Vercel (decision 0148): acme/visr, SvelteKit's adapter's shape, `/blog/[slug]` one function kept by the `__pathname` its route adds; MISS, HIT, each page apart, an unlisted parameter a HIT, STALE then rendered behind, the bypass cookie and the revalidate header; kept across a router restart, sent to a moto bucket and taken back by an agent that lost them; and Gatsby's deferred page MISS then HIT (flow 126) | 2026-12-08 | Pass |
| 128 | A build output's route transforms apply as on Vercel (decision 0149): acme/visr's first route takes a visitor's own `__pathname` away (by its name, and percent-encoded), sets a request header the function reads over a visitor's own, sets a response header on functions and files alike and deletes those that start `x-powered`; a route sets the path its function is given; the deploy warns of nothing | 2026-12-08 | Pass |
| 129 | A build output route's conditions apply as on Vercel (decision 0150): acme/visr's routes match only a request with an `rsc` header, a host whose name a group takes into the destination, a request with no valid `session` cookie (403), and a query parameter by its decoded name; a condition on the router's own header is never met by a visitor; a route whose condition cannot be read is left out and named on the deploy | 2026-12-08 | Pass |
| 130 | vercel.json's conditions are judged as a build output's (decision 0151): acme/vcond's rewrite guarded by a `role` cookie `{"eq": "admin"}` answers only `role=admin` (a `guest` gets the fallback), a `missing` whose pattern a visitor's header makes give up never lets its route apply, a query condition finds `q s` by its decoded name, and a test Vercel does not name fails the deploy with where it is while production keeps serving | 2026-12-08 | Pass |
| 131 | What a route's conditions capture fills it (decision 0152): acme/vcond's rewrite and header rule fill `:team` from a `team` cookie given no value, a redirect fills `:major` from a header's named group and `:host` from a host pattern, a `next` query value arrives escaped in `Location` (its CR and LF as `%0D%0A`), and a visitor's `:name$1` is never filled again; acme/visr's build output route fills `$team`, `$host` and `$next` the same way | 2026-12-08 | Pass |
| 132 | A rewrite's query (decision 0153): acme/vapi's `/blog/:slug` to `/api/q` hands the function `slug`, `/find` to `/api/q?mode=fast&from=find` keeps a visitor's `mode` over the destination's, and `/u/:id` to `/api/users/:id?from=u` a visitor's `from`; acme/vplain's app hears `/v1/:path*` to `/api/:path*?from=v1` with the visitor's query over `from=v1`, `/p/:id` to `/item` as `/item?id=7`, and `/t/:id` to `/item?tab=info#top` without its fragment, the visitor's `tab` kept | 2026-12-09 | Pass |
| 133 | A route's `env` (decision 0154): acme/vplain's rewrite of `/sec/:p` to `/$SECTION/:p?not=$OTHER` listing `SECTION` reaches the app as `/docs/x?not=$OTHER`, its redirect of `/go/:p` to `$SITE_URL/:p` answers 307 to `https://example.org/start`; acme/visr's build output route fills `$SITE_NAME` in its `dest`, its headers and its transform's `args`, never the unlisted `$OTHER`; the router's file of each revision is mode 600 and holds only the names its routes list | 2026-12-09 | Pass |
| 134 | A framework's cache folders and Vercel's 5 GB (decision 0155): acme/vgatsby's first build starts from nothing and keeps npm's downloads (991 MB) and Gatsby's `.cache` and `public` (201 MB), past the old 1 GB and within 5 GB; its second puts both folders back, its npm install takes 1 minute where the first took 4 and its queries are not run again; a commit that holds `public/robots.txt` is built as it is, its log saying "the commit holds public, so its framework's caches are neither put back nor kept", and serves that file | 2026-12-09 | Pass |
| 135 | One build path (decision 0156): acme/vgatsby's revision built before it, its container stopped, comes back up seeing its build at `/weft/build` and at its server path and serves its pages, SSR, DSG and function (200); its first build at `/weft/build` keeps webpack packs naming `/weft/build`, and its second takes Gatsby's JavaScript bundles in 1.2 s (7.7 s), its HTML renderer in 0.9 s (10.6 s), its rendering engines in 4.0 s (22.8 s) and Gatsby's whole build in 12.7 s (50 s); acme/nxcache's second build compiles in 1.1 s (3.8 s); `weft run nxcache` runs in `/weft/build` and sees none of the agent's data | 2026-12-09 | Pass |
| 136 | Hugo and Zola (decision 0157): acme/vhugo, a `hugo.toml` and content with no `package.json`, deployed with `HUGO_VERSION=0.139.0` builds with the Hugo fetched from a stand-in GitHub, checked against its release's sums, keeps it on the server and serves `public`; acme/vzola with `ZOLA_VERSION=0.15.0` (no digest, no pin) is refused saying why and keeps nothing, with `0.21.0` builds checked by GitHub's digest, with `latest` is refused as no version; Hugo 0.140.0 whose archive no longer matches its sums fails and production keeps 0.139.0 | 2026-12-09 | Pass |
| 137 | Jekyll and Middleman (decision 0158): acme/vjekyll, a Jekyll 4 site with a Gemfile and no `package.json`, builds on Ruby's official image pulled once with buildah by its digest (`bundle install` compiling eventmachine and the rest, `jekyll build`) and serves the `out` its config names; a second deploy keeps the image and installs no gem; acme/vmiddle, a Middleman 4 site, builds into `build` and serves it; a probe branch's build runs as nobody on Ruby 3.3.14, reads the server's certificates at `/weft/certificates`, sees no `/etc/weft`, none of the server's home and of the agent's data only the folders to its own home, and cannot write the system | 2026-12-09 | Pass (fixed: certificates under a folder the image keeps to root) |
| 138 | Functions in `api/` on Bun (decision 0159): acme/vbunfn, a site whose TypeScript functions in `api/` use `Bun.version` and whose vercel.json says `bunVersion`, with no `package.json`, runs them in `bun .weft/function-host.mjs` as nobody, with Bun fetched beside npm, a function's source never served and a JSON body parsed; acme/vbunfnpkg asks with `engines.bun`; acme/vbunsite, files with `bunVersion`, says nothing of it runs on Bun | 2026-12-09 | Pass |
| 139 | Build output functions on Bun (decision 0159): acme/vbunout, a build output whose `.vc-config.json` files give `api/runtime` and `api/again` to Bun (`bun1.x`) and `api/node` to Node, runs a function host on Node that hands the Bun functions to one Bun beside it, in a 0700 folder of the app's own `/tmp`, removed when that Bun stops and started again on the next request; acme/vbunoutall, every function on Bun, runs one host on Bun; Bun fetched once the build has run | 2026-12-09 | Pass |
| 140 | `weft login` in Chrome (decisions 0013, 0120): the real CLI's page, followed in Chrome through the GitHub stand-in as octocat, confirmed with "Sign the CLI in"; Chrome follows the 303 to the CLI on `127.0.0.1` with nothing refused by the page's policy, the CLI keeps its token and `weft whoami` answers octocat; before the fix Chrome refused the redirect (`form-action 'self'`) and the CLI was never answered | 2026-12-09 | Pass (fixed: the page's policy names the CLI's own port) |
| 141 | MCP from the control plane (decision 0161): a client following MCP's authorization spec finds where to sign in from `/v1/mcp`'s 401, reads both metadata documents, registers (its non-loopback redirect dropped), and opens the authorization in Chrome, which signs in through the GitHub stand-in as octocat and shows the consent page (desktop and phone, nothing refused by its policy); Allow sends Chrome to the client's listener on `127.0.0.1` with the code and its state unchanged; the exchange gives a 90-day bearer token (`no-store`), the same code again `invalid_grant`; `initialize` answers 2025-11-25, 91 tools, `whoami` octocat, another site's Origin 403; Claude Code itself reads the 401 as "Needs authentication"; octocat removed, the token is refused | 2026-12-09 | Pass |
| 142 | A private project (decision 0167): acme/site and acme/shop deployed, `weft networks create shop`, `weft networks add shop site shop`, then `weft access private shop on`; the router answered shop and its preview "No app is deployed at ..." (404), as a name it does not serve, the name server `ENOTFOUND` for both, and site resolved and served as before; the agent's `routes.json` held shop's two names under `private`, and under `calls` the team's two projects, the network, and both production apps on srv_a at their names; shop's container, made before it went private, ran on unchanged; `off` served shop again within 2 s (its preview 401) and its name resolved within 1 s | 2026-12-10 | Pass |
| 143 | A call between a team's apps through the router (decision 0167), with the agent's part (layer 6) stood in by hand: on the stack with acme/site and acme/shop in the network `shop`, `callers.json` listing port 21901 for site's production revision; the router wrote it back in `callers-held.json` within 0.4 s; `curl -H 'Host: shop.internal' 127.0.0.1:21901` answered shop's own 200 ("shop v1 greeting=hello"), `billing.internal` a 404 "billing is no project of this team." and `shop.weft.localhost` a 404 that says how an app names another; with shop private, visitors got 404 for shop.weft.localhost and shop.internal at :8080 while the caller port still answered 200; with site taken out of the network, 403 "This app is in none of its team's networks.", and 200 again once it was back; shop's access log read "allowed a call from site's production (a private network) from 127.0.0.1"; the port left out of `callers.json` was let go within a second (connection refused) | 2026-12-10 | Pass |
| 144 | A team's apps call each other by name (decision 0167), the agent's part included: acme/front deployed beside acme/shop and acme/site; the agent gave front's and shop's revisions a caller port each in `callers.json`, the router held both, and front's container read the team's three projects as `<project>.internal` in its `/etc/hosts`; front, in no network, got shop's 403 "This app is in none of its team's networks."; added to the network `shop`, within 1 s shop answered 200 "called by team:team_default:project:front:environment:production, checked", its `x-weft-caller` checked against its own `WEFT_IDENTITY_KEY`; `billing.internal` did not resolve (ENOTFOUND) and `site.internal` served site; with shop private, visitors got 404 at shop.weft.localhost and as `shop.internal` at :8080, and front's call 200; front taken out, 403 within 1 s; front's preview of `feature` got its own port, and its call 503 "shop has no preview of feature, and shop keeps previews from production."; the stack restarted, `callers.json` came back unchanged and the call answered at once; shop's access log read "allowed a call from front's production (a private network) from 127.0.0.1 at shop.weft.localhost"; with a router that counts refusals, front taken out of every network and then put in `edge` alone, shop's log read "refused a call from front's production (front is in none of the team's networks)" and "... (front shares no network with shop) from 127.0.0.1 at shop.weft.localhost: 2 requests", and front's call to `billing.internal` counted nowhere | 2026-12-10 | Pass |
| 145 | A call to an app on another of the team's servers (decision 0167): `up.sh`'s stack with srv_a's router serving HTTPS on 127.0.0.1:8443, and a second root agent, srv_b (8192 MB, `WEFT_PUBLIC_ADDRESS=127.0.0.2`), with its router on 127.0.0.2:8080 and :8443; `billing` (acme/shop) placed on srv_b, and the routing table's `calls.servers` naming both servers with their routers' keys; front, on srv_a, calling `billing.internal` got 403 "front shares no network with billing.", decided on srv_a; within 2 s of `weft networks add shop billing`, 200 "called by team:team_default:project:front:environment:production, checked", signed by srv_b's router and checked with srv_b's `WEFT_IDENTITY_KEY`; billing's access log on srv_b read "allowed a call from front's production (a private network) from 127.0.0.1 at billing.weft.localhost: 22 requests"; srv_b's channel refused a TLS client with no certificate ("certificate required"), one with an Ed25519 key its table does not list ("access denied") and TLS 1.2 ("protocol version"); a visitor at srv_b sending `x-weft-hop-caller` and `x-weft-caller` got "called by no app"; with srv_b's router stopped, front's call answered 503 "billing runs on another of the team's servers, which cannot be reached right now." in 13 ms, and 200 once it started again; a call across took 8 ms through front, as one to shop on srv_a did; billing taken out of the network, 403 within 2 s | 2026-12-10 | Pass |
| 145 | The same from a spread (decisions 0167 and 0178; `specs/tla/SpreadCallers.tla`): `up.sh`'s stack with HTTPS and srv_b at 127.0.0.2 as above, apps as plain processes, so srv_b's `callers.json` was written by hand with front's revision; `front` and `shop` both home on srv_a in one network. Before the spread, front's call from srv_b answered 502 "The server this app runs on did not take the call"; a spread of front on srv_b put in the store (as the autoscaler ends a quiet app's, within minutes), both tables named srv_b in front's `also_on` and listed its key, and the call answered 200 "called by team:team_default:project:front:environment:production, checked", serving and leaving alike; srv_b naming shop, which it does not run, got 403 "The server that sent this call does not run the app it names."; the spread gone, 502 again | 2026-12-24 | Pass |
| 145 | The same while the app called moves (decisions 0167 and 0071; `specs/tla/CallMoves.tla`): `stack.sh up` with HTTPS and srv_b at 127.0.0.2 as above, apps as plain processes, so both servers' `callers.json` were written by hand with `web`'s revision; `web` (acme/front) and `api` (acme/shop) on srv_a in one network, `http://api.internal/caller` asked every 50 ms from `web`'s port on srv_a while `weft servers drain srv_a` moved both: 821 of 821 calls answered 200, the longest held 10.2 s. Then `pay` (acme/shop) on srv_a, moving to srv_b where `web` ran by then: from srv_b, 200 while its table said it was arriving and srv_a still ran it, 503 "pay is moving between the team's servers. Try again in a moment." for the 10 s of the switch (a call that crosses to a server the app leaves goes no further), 200 after; from srv_a, 359 of 359 answered 200 | 2026-12-25 | Pass |
| 146 | A server whose apps run as plain processes is called out (decision 0167): a control plane in memory on 127.0.0.1:4790 with two real agents, srv_plain (`WEFT_RUNTIME=processes`, "apps run as plain processes of the agent's user") and srv_boxed (root, runc: "apps run in containers"); `weft servers diagnose srv_plain` printed "It runs apps as plain processes, so its apps cannot reach a private network (`journalctl -u weft-agent` says why)." under its agent's line, and srv_boxed's diagnosis said nothing of it; `--json` gave srv_plain's agent `plain_processes: true` and left the key out of srv_boxed's | 2026-12-10 | Pass |
| 147 | Related projects (decision 0167): acme/relweb, whose vercel.json names `front` and `prj_nowhere` and whose build and server ask `@vercel/related-projects` 1.1.1 (installed by its build from npm) where `front` is; its production deploy warned "names prj_nowhere, which is no other public project of this team", and the package answered `https://front.weft.localhost` at build and run time; its preview of `feature` answered front's preview of `feature`, `https://feature--front.preview.weft.localhost` (front's preview frozen); a preview of `other`, of which front has none, the app's own default (`"preview":{}`); with front private, the deploy warned again and the variable was `[]`; `weft import vercel storefront` kept `prj_storefront` (Postgres's `imported_from`), and relweb's vercel.json naming `prj_storefront` gave the package `https://www.storefront.example`, the imported custom domain, as storefront's production | 2026-12-10 | Pass |
| 148 | A private project's crons and jobs (decision 0167): on `up.sh`'s stack restarted on this build, with acme/shop (whose vercel.json runs `/api/tick` every minute) private since flow 142, shop's names were in `routes.json`'s `private` alone, and a visitor's `/api/tick` (with no key, and with a made-up `x-weft-local-key`) answered 404 "No app is deployed at shop.weft.localhost."; `weft logs shop` held no cron line after 02:29, when it was last public, until this build, whose agent called it at 09:48 and 09:49 (`cron ... GET /api/tick answered 200`); `weft jobs enqueue shop --path /api/email` was delivered on its first attempt (200, `done`). The first call, at 09:47:33, answered 502: the agent ran that minute's cron in the second it started shop again after `up.sh`, while the router still held the ports of the run before |
| 149 | A private project's pull request (decision 0167): on `up.sh`'s stack started with `WEFT_GITHUB_TOKEN=stand-in`, shop private since flow 142, pull request #31 opened from `feature/login` on the GitHub stand-in and the branch deployed; its one comment read "Failed" (the branch was not in the stand-in's acme/shop yet), then, edited once the branch was made and deployed again, "| Ready | Private: `http://shop.internal` | `rev_…` at `6a095b7` |" and "shop is private: it has no public address, and only this branch's previews of the projects in its networks reach it", with no `https://` link and no smoke test; the preview's name answered a visitor 404. `weft deploy` and `weft deployments list` still print the preview's public URL, still to change | 2026-12-10 | Pass |
| 150 | A private project is not checked from outside (decision 0167): on `up.sh`'s stack, `weft uptime shop` (private since flow 142) had read "up" for 383 checks, every one the router's 404 for a name it does not serve to visitors; with the control plane on this build from 10:21:40, shop's newest check stayed 10:21 while site's were made at 10:22, 10:23 and 10:24 (200). `weft uptime shop` still shows the checks made before, and says it is checked from outside, still to change | 2026-12-10 | Pass |
| 151 | A private project shows the address its networks reach (decision 0167): on `up.sh`'s stack on this build, `weft projects list` and `weft projects get shop` gave shop's URL as `http://shop.internal` (every public project's stayed `https://<name>.weft.localhost`), `--json` with `"private": true`; `weft deployments list shop` gave each deployment `http://shop.internal`; `weft uptime shop` said "shop is private: it has no public address, so nothing checks it from outside" where flow 150 still listed its old checks, while `weft uptime site` read 396 of 396. In Chrome, signed in as octocat at 1280 and 390 wide: the list, shop's page and its deployments showed "Private" and `http://shop.internal` as words, no link to it on the page, and the Domains tab said why shop can have no domain, with no form to add one; no sideways scroll at either width | 2026-12-10 | Pass |
| 152 | The Access tab makes a project private or public (decision 0167): on `up.sh`'s stack of flow 151, in Chrome signed in as octocat at 1280 and 390 wide, shop's Access tab began "Private: visitors are answered 404, and only the projects in its networks reach it, at http://shop.internal. The rows below hold once it is public again." with "Make public" marked for a person to confirm, while the router answered `Host: shop.weft.localhost` 404; "Make public" turned the row to "Public: visitors reach shop at its own address", the header linked `https://shop.weft.localhost` again and the router answered 200; "Make private" put the row, the Private mark and `http://shop.internal` back, and the router answered 404 again. storefront, which answers on `www.storefront.example`, was refused with "storefront answers on www.storefront.example: remove its custom domains first, as a private project has no public address"; no sideways scroll at either width | 2026-12-10 | Pass |
| 153 | The Networks page (decision 0167): on `up.sh`'s stack, in Chrome signed in as octocat at 1280 and 390 wide, with front's `/call/shop/caller` asked through the router after each change made on the page: the card `shop` read "shop holds front, shop and site: each reaches the others at http://<project>.internal." and front's call reached shop (200, "called by team:team_default:project:front:environment:production, checked"); "Take out" on front made shop answer it 403 "front shares no network with shop."; "New network" made `pair` ("Made the network pair: put projects in it below."), "Put in" front and then shop, the select back at "Pick one" each time, and the call reached shop again; "Let previews reach production" turned pair's line to "Previews reach the same branch's previews, and production where a project has none."; deleting pair, its name typed in a dialog centred over the page, made shop answer 403 again, and putting front back in shop 200. Each answer had changed by the first call after the page showed the change (3 to 15 ms). front's Access tab read "In shop, with shop and site: each reaches the others at http://<project>.internal." with "See networks" leading to the page, and the list of projects linked `/networks/`; no sideways scroll at either width. The first screenshots showed every confirm dialog at the window's top left, its title above it: fixed here (see Known fixes) | 2026-12-10 | Pass |
| 154 | The router holds requests for apps its server is starting again (decision 0034): on `up.sh`'s stack on this build, front (acme/front, in a runc container whose network pasta joins to the server's, on 127.0.0.1:20159) asked through the router every 0.1 s; its agent stopped with SIGTERM (11:34:05), then everything that held 20159 (pasta and the holder it starts, `sleep`) killed and front's container killed with `runc kill`, as a restart of the server leaves them: a connection to 20159 was refused, and the 9 requests sent while no agent ran answered 502 in about 1 ms from the ports the router still held. The agent started at 11:34:06.395 and said "1 of the 3 apps' addresses the router was sent answer nothing: it holds their requests"; `upstreams.json` was written 6 ms later without front, and again 0.63 s after the start, once the runtime listed what runs, with front on its new port (28198). Of the 125 requests from the start, the one sent 1 ms after it, before the agent's first step, answered 502; the next was held 1.02 s and answered 200 from the restarted front, and the other 123 answered 200 in under 6 ms. With the build before this one, which wrote only once the runtime was up, 5 requests in the agent's first half second answered 502. Flow 148's 502 at 09:47:33 was this. Found on the way: with pasta killed and its holder left, the port still took connections nothing answered (the holder shares pasta's listening socket), a request waited 1.7 s for a 502, and the agent's check read the port as answering | 2026-12-10 | Pass |
| 155 | An app whose network ended starts again (decision 0166): on `up.sh`'s stack on this build, front (in a runc container whose network pasta joins to the server's, on 127.0.0.1:28198, held by pasta 22334 and its holder `sleep`) asked through the router every 0.1 s; pasta alone killed with KILL at 11:42:07.750, its holder left, as a crash leaves them. The request sent 23 ms later waited 0.90 s and was answered 502; the next, 1 s after the kill, was held 0.21 s and answered 200 from front started again on 29921 (`> node server.js` at 11:42:08 in `weft logs front`), 28198 let go; every one of the 212 requests after the kill but that first answered 200. Before this build the port went on taking connections nothing answered and front read as running | 2026-12-10 | Pass |
| 156 | Every SSH session in the audit trail (decision 0016): on `up.sh`'s stack on this build, given flow 40's release (`WEFT_RELEASES_URL=http://127.0.0.1:4799`), a real sshd on 127.0.0.1:2223 that took passwords and let in one throwaway user, `wefttest`, with sudo (`tools/e2e/systemctl` first on its path). `weft servers connect`, then `install --password` with a password piped in (10.6 s): `weft activity` listed three sessions, each as it began and as it ended, under "the operator's token": "began an SSH session on srv_06wvm35ex9a8jnt8 to add the key ssh-ed25519 …vwo/sEJQ2I weft@srv_06wvm35ex9a8jnt8 to wefttest's authorized_keys, as wefttest@127.0.0.1:2223 with a one-time password" (why "while installing Weft"), "to read what the server runs" and "to run Weft's install script through sudo", each ended "it exited 0". `rotate-key` (0.38 s) added three (add the new key, check that it signs in, take the old one out, the keys told apart by their ends), `revoke-key` (0.15 s) one, `rotate-key` with no key held none (it printed the command, run by hand), `rotate-key` with sshd stopped (exit 7) one that ended "could not reach the server over SSH: 127.0.0.1:2223: Connection refused (os error 111)", and `remove` (9.5 s) two, "to take Weft off the server" and the key, "while removing the server": 16 sessions' entries in Postgres before the removal. `weft servers diagnose` listed them all. The password and the agent token the install script handed over (103 characters, read back from the server's `agent.env`) were in none of `weft activity --json`, the diagnosis, every command's output, sshd's log, the control plane's log or the activity table. In Chrome as octocat: connected and installed a second server with "Use a password instead" (the field empty as it was sent, the page never holding the password): the Activity tab read "octocat began an SSH session ... with a one-time password" with "while installing Weft" under it, the refused rotation's end with its "not done" badge; Diagnose saved a file holding the six entries; no sideways scroll at 1280 or 390 px and no page error. Both servers removed, Weft taken off this machine, the user and sshd gone | 2026-12-10 | Pass |
| 157 | A bucket that stops answering reads as degraded (decision 0169): on `up.sh`'s stack on this build, with moto as the team's bucket (`e2e-weft`) and `weft storage show --json` answering `"degraded": []`, a deploy of site left its build and cache in the bucket. moto stopped (13:48:06.37), the next deploy went live from srv_a's own disk, and within a second `weft storage show` read "Degraded: the bucket stopped answering one of the team's servers. Builds made there wait on its disk and are sent once it answers." with `srv_a  0s ago` and why, and `weft servers diagnose srv_a` "The bucket stopped answering it 0s ago: ...". The reason first said the same cause four times, once per kind of call; after a fix it reads "the store could not write, read, delete or list: io: Connection refused (os error 111)", and the agent started again on it still said so, the control plane keeping "1m ago" from the first word. moto back with the bucket made again (13:49:44): the agent's next try sent the waiting build at 13:50:34 ("kept this build in the team's bucket now that it takes it"), and the notice went with its next claim, 70 s after the bucket came back. A second outage read the same through `weft mcp`'s `show_storage`; `weft storage disconnect` cleared it | 2026-12-10 | Pass, after a fix |
| 158 | The Servers page says a bucket stopped answering (decision 0169): on `up.sh`'s stack on this build, with moto as the team's bucket (`e2e-weft`) and the dashboard built from this tree, moto stopped (14:10:57) and site deployed: `weft storage show` read Degraded 4 s later, and the Servers page, signed in as octocat, showed above the bucket "Degraded: the bucket stopped answering one of the team's servers. Builds made there wait on its disk and are sent once it answers." and "srv_a 20 seconds ago: the store could not write, read, delete or list: io: Connection refused (os error 111)", its time titled with the clock time, at 1280 and 390 px, nothing scrolling sideways. moto back with the bucket made again (14:11:34): `weft storage show` cleared at 14:12:18, and the page then showed no notice. With the forms that add a server and a bucket open together, the browser features had found two buttons named "Connect" and, with a cloud account's form, two fields named "Region"; after a fix the page shows "Connect the account", "Connect the bucket", "Region" and "Bucket region" | 2026-12-10 | Pass, after a fix |
| 159 | Replicas follow how an app answers (decision 0170): on `up.sh`'s stack on this build (`WEFT_E2E_MEMORY_MB=16384`, where srv_a had no memory left for another replica), queue (acme/queue, Python's single-threaded `http.server`, 0.1 s an answer) on srv_a: 12 requests one after another, each 0.102 s at curl, and the agent kept its calm speed, 13 answers, the middle one 100.35 ms. Four clients for five seconds (15:13:39.8): each one's first four or five answers took about 394 ms, then about 190 ms, once the agent had learnt 3 in flight a replica (the router's middle answer 192.5 ms over 70, more than twice calm, its busiest replica 4) and run `web-2` beside `web`, `/who` answered by two pids in turn and `pgrep -fc 'python3 server.py'` 3, then 6; 70 answered, all 200. One replica again at 15:14:58, 74 s after the last request, the target still kept; 12 more one after another and it was forgotten. front (Node, answering several at once) given the same: 1,705 answers four at a time, the middle 0.5 ms against a calm 0.75 ms, nothing learnt, one replica | 2026-12-10 | Pass |
| 160 | A cloud's region and token checked with the provider on connect (decision 0171): on `up.sh`'s stack on this build, against the cloud stand-in (`tools/e2e/cloud.mjs`), with a token it takes: `weft clouds connect hetzner --region fra1` exited 3 with "`fra1` is not a region where hetzner makes Weft's servers (cx22): it has ash, fsn1, hel1, hil, nbg1 and sin", digitalocean in fsn1 with its ten regions and vultr in fra1 with its thirteen; with a token starting `bad`, each provider's refusal in its own words and then the token to make (DigitalOcean's custom scopes, a Hetzner project of Weft's own, a Vultr user's policy), exit 3. Vultr's answered "Invalid API token.. An API key": after a fix the provider's full stop is said once. Nothing was kept; then hetzner in " NBG1 " (kept as nbg1), digitalocean in fra1 and vultr in ewr connected. `weft mcp`'s `connect_cloud` in fra1 answered the same refusal (`isError`). `weft clouds connect --help` lists each provider's token. In Chrome as octocat at 1280 and 390 px: the form's API token field is described by the chosen provider's token, changing with Hetzner, DigitalOcean and Vultr, and Region suggests fsn1, fra1 and ewr; Hetzner in fra1 was refused in the form with the regions it has, the token left in its field, no page error and nothing scrolling sideways | 2026-12-10 | Pass, after a fix |
| 161 | Every job has a span and a telemetry event (decision 0172): on `up.sh`'s stack on this build, its control plane given the PostHog stand-in (`tools/e2e/posthog.mjs` on :4712, `WEFT_POSTHOG_KEY=phc_e2e`). site deployed: the control plane's log read `INFO job{id=job_v4j4vmms9mhqfys0 kind="build" key=build:rev_hgprhhdz6vneftf9 project=prj_xpg87mmh5p2xx9r0 revision=rev_hgprhhdz6vneftf9}: queued`, then "handed to the server server=srv_a attempt=1", "succeeded" and `event="job.finished" kind="build" outcome="succeeded" attempts=1 seconds=0`, and the agent's, in the same job's span, "taken lease_seconds=30" and "succeeded". A deploy of a branch that does not exist: "failed" with why on both sides, and `outcome="failed"`. `weft run site` the same with `kind="run"`. The agent paused (SIGSTOP) once it had said "taken" for a `weft run` of `sleep 8`: 30 s later the control plane wrote "stopped_responding reason=the server stopped responding on every attempt" and `outcome="stopped_responding" attempts=1 seconds=30`, and, resumed, the agent "succeeded (not reported: the lease was lost)". Paused before it had read its claim, the agent never took the job, and the control plane ended it the same way. PostHog's stand-in took each `job.finished`, under `team_default`, with attempts, kind, outcome, project and seconds, strings as every Weft event's properties are, and no reason. Lines carry no time and no colour. The agent's line for a renewal refused said the job had gone to another server, where it may only have run out: after a fix it says the control plane no longer holds the job for this server | 2026-12-10 | Pass, after a fix |
| 162 | Weft's cookies kept to their hosts over HTTPS (decision 0173): `up.sh`'s stack on this build with `WEFT_PUBLIC_URL=https://localhost:4443` behind `tools/e2e/https.mjs`, srv_a's router restarted with HTTPS on :8443 (`WEFT_ROUTER_SCHEME=https`) and the stack's certificates for `feature-login--shop.preview.weft.localhost` and `evil.preview.weft.localhost`. The control plane said as it started "previews at preview.weft.localhost share a site with weft.localhost, so a preview's script can set cookies weft.localhost is sent, and the other way round (Weft's own cookies stay with their hosts): give previews a domain of their own with WEFT_PREVIEWS_DOMAIN". A preview of feature/login opened with `curl`: 303 to sign-in with `__Host-weft_pending=...; Path=/; ...; Secure`. In Chrome as octocat: the dashboard's session was `__Host-weft_session`, host-only, `Path=/`, Secure, HttpOnly; the preview sent Chrome to sign in and back, Chrome sending it no cookie, then `__Host-weft_pending`, then `__Host-weft_preview` alone, and served the app. In a second browser, a page on the sibling host set octocat's preview session with `Domain=preview.weft.localhost`: Chrome kept it as `weft_preview` for the whole domain and refused it under the `__Host-` name; it sent `weft_preview` to the preview, which sent that browser to sign in. octocat's dashboard session planted as `weft_session` on `localhost` showed the sign-in page; the same value under `__Host-weft_session` was signed in. `weft login`'s page (`/v1/auth/cli`) over HTTPS: to sign-in when signed out, "Sign the weft command line in as octocat?" when signed in. Screens at 1280 and 390 px | 2026-12-10 | Pass |
| 163 | A self-hosted Weft upgraded and put back with one command each, every visitor answered (decision 0175): the heavy suite's timed part on GitHub's runners (run 48644358457, on 9653988), on a fresh ubuntu-latest and a fresh ubuntu-24.04-arm runner, `tools/timed-test.sh build` having published this tree as releases 0.0.2 and 0.0.1, each signed. Self-hosted on 0.0.1 in 198.7 s (x86) and 43.1 s (arm64), a site deployed from a folder; then, with a visitor every 20 ms, `self-host.sh` run again with `WEFT_VERSION=0.0.2`: within 26.1 s (x86) and 29.7 s (arm64) `weft agents rollout` named 0.0.2, the server read online on 0.0.2, `current` led to 0.0.2 and the router's process ran 0.0.2's `weft-router`. Run again with `WEFT_VERSION=0.0.1`: all of it back on 0.0.1 in 26.0 s and 29.6 s, the site answering to the same operator's token. Visitors answered: 2478 of 2478 (x86), 2796 of 2796 (arm64). Both logs then said "FAILED at line 110" in a run that passed: the script's cleanup killed the visitor loop, which had already left, and `set -E` handed that `kill` to the ERR trap. After a fix the cleanup drops the trap first | 2026-12-10 | Pass, after a fix |
| 164 | The runbooks walked through (docs/guide.md, "Going back"; docs/self-hosting.md, "When something goes wrong"): on `up.sh`'s stack on this build, project rb from acme/site. v1 then v2 live; `weft rollback rb` said "rb now serves rev_t7jcmv7ndret2tsn" and the router served v1 within about a second, with no build. v3 pushed: built ready while production stayed on v1 (held, decision 0040), and `weft promote rb rev_cwgtdq9yyygg7efd` made it live in about 2 s; v4 pushed went live by itself. The preview answered 401 to nobody and 200 to `x-weft-protection-bypass` with a token from `weft bypass create rb`; of two such tokens, `weft bypass revoke rb <id>` had the first refused (401) on the next request while the second still opened it. `weft share rb` was refused until `weft access allow rb share-links`; then the link answered 303 with a cookie that opened the preview, and `weft access deny rb share-links` had that cookie refused within 0.5 s while a bypass token still worked. An agent token (`weft tokens create --name ci --project rb --reach production`) listed its deployments, was refused another project's creation (exit 4), and after `weft tokens revoke` was refused at once (exit 4). The operator's token rotated: the control plane stopped (SIGTERM) and started again with a new `WEFT_TOKEN`; the old one was then refused (exit 4), the new one answered, srv_a, calling in with `WEFT_AGENT_TOKEN`, read online within 2 s, and a rollback made through it went live in 0.5 s. A visitor every 50 ms to rb's production, through both of the control plane's restarts and the minute it was down between them: 1058 of 1058 answered | 2026-12-10 | Pass |
| 165 | The secret key changed at the control plane (decision 0176): this build's control plane on a database of its own on `up.sh`'s Postgres, restarted through each phase. On the old key alone it said "values are sealed and keys signed under the secret key 1aeb0e9c"; a project made with an idempotency key and GREETING=hello set. With `WEFT_SECRET_KEY_NEXT` it said "WEFT_SECRET_KEY_NEXT's key c9981655 is accepted beside it" and read hello. Switched (the new key, the old in `WEFT_SECRET_KEY_BEFORE`): it said "2 variables and 1 kept answer now" were under the key before, its pass said "sealed again under c9981655: 2 variables and 1 kept answer" once, and hello read back; started switched again, "no values now". On the new key alone: settled, hello. On the old key alone it did not start (exit 1): "2 variables and 1 kept answer are sealed under no key this control plane holds", naming `WEFT_SECRET_KEY_BEFORE`, `WEFT_SECRET_KEY` and `WEFT_SECRET_KEY_LOST=1`; with `WEFT_SECRET_KEY_LOST=1` it started, said they "stay as they are, unread", and reading GREETING answered "GREETING does not open". Both `_NEXT` and `_BEFORE` set: refused at start. Then servers and apps, curl as the agent: on the old key (4ef4961e) a server connected and its install script's key claimed a build, whose revision recorded `app_key` 4ef4961e (a new server's first call leaves `keyed` empty, its record made by that call; the next fills it). Switched to the new key (8b8a0d50): a claim with the old key answered 200 with `x-weft-server-key` and `keyed` read 4ef4961e; a claim with the handed key answered 200 with no header and `keyed` read 8b8a0d50; a second deploy's build recorded 8b8a0d50, the first revision still 4ef4961e. On the new key alone the old server key was refused (401), the handed one answered 200. Then this build's agent, started with its server's install-script key: on the old key (efbc52a1) `keyed` read efbc52a1 and no `server-key` was kept; switched to the new key (1cef2396), `keyed` read 1cef2396 and `server-key` held the handed key, mode 600; on the new key alone the server stayed online, and the agent, restarted, was seen again (`last_seen` after its restart) while the install's key alone was refused (401). The agent's log said nothing refused. Then this build's router, serving the routing table the control plane sent the server's key, written where it reads it: on the old key a share link for a ready preview (`feature--shop.preview.weft.localhost`) opened it (the link 303, then / 200), the table naming `key` ed25519:6d9c… and no `keys`; accepting the next key, the table named both, the old first, and the link opened; switched, both, the new (ed25519:8a50…) first, and the link made before opened, as did one made then; on the new key alone, one key again: the link made before was refused (401, "This preview is open to people who sign in") and the one made since opened. Then `weft secret-key status`, the operator's, on a database of its own with curl as the agent: settled on the old key (356fe76e) it said "Settled on the secret key 356fe76e: no change of it is under way", and the team's agent token was refused (exit 4, "only the control plane's operator"); accepting, "Accepting the next key 143e25bd beside 356fe76e ... (2 variables, 1 SSH key and 1 kept answer now)" and to switch every control plane to it; switched, after the start's pass had sealed those again, it listed the server that had not called in (srv_4pqdmv5dfcjv0jep, team_default) and production's revision given its key under the key before, and said "leave WEFT_SECRET_KEY_BEFORE set"; once the server had called in (handed its key, then a call with it) and production was deployed again and its build claimed and reported with the new key, "Nothing is left under the key before: remove WEFT_SECRET_KEY_BEFORE", `--json` `may_end` true with every list empty; on the new key alone, settled on 143e25bd, and `weft env pull` read GREETING=hello. A control plane with no database and no key said it "keeps nothing past its own life". Then `install/self-host.sh rotate-secret-key` as a self-hoster runs it, in a mount namespace of its own (`/etc/weft` a tmpfs, the machine's own left untouched, `systemctl` a stand-in that restarts this build's control plane from its settings, on Postgres), curl calling in every 2 s as the server's agent and building what it claimed: with the weft command of a release before the change it refused ("did not say where its secret key stands: upgrade Weft first", exit 1) and the settings were as they were; an unknown command was refused; run once, it switched (`WEFT_SECRET_KEY` a new key, `WEFT_SECRET_KEY_BEFORE` the old, the settings still mode 600 with a line of the operator's own kept), waited, and named production's deployment to deploy again, saying to run it again, exit 0; production deployed again (the agent handed its new key, the build reported 200), run again it carried on, said "Nothing is left under the key before: removing it", and left `WEFT_SECRET_KEY` the key it had switched to with no `WEFT_SECRET_KEY_BEFORE`, settled on 50ca89cc, `weft env pull` reading GREETING=hello; a change begun by hand with `WEFT_SECRET_KEY_NEXT` moved to that key the same way in two runs; the agent's key was taken at the end (200) | 2026-12-10 | Pass |
| 166 | A server stays online through a build longer than a minute (decision 0074): on `up.sh`'s stack, project slowbuild from a repository whose `vercel.json` builds with `sleep 90`. With the control plane built before this change, srv_a, polled every 5 s with `weft servers list`, read online until 50 s into the build and offline from 55 s until the build ended at 91 s, and the activity log said "srv_a went offline: its apps keep serving as they were, and deploys to it wait until it is back" 58 s in, then "back online after 2 minutes". The control plane restarted on this build with the same settings: the same build of 90 s, srv_a read online at every poll, its last call moving every 10 s with each renewal of the build's lease, and nothing went into the activity log | 2026-12-11 | Pass, after a fix |
| 167 | A failed server's apps started on another (decision 0177): this build's control plane on Postgres, its name server on 127.0.0.1:5355 publishing private addresses, and two servers on one machine, each a real agent and router on an address of its own at port 80: srv_one at 127.0.0.1 (2048 MB), srv_two at 127.0.0.2 (4096 MB). shop, a Procfile app from acme/shop, was placed on srv_two, answered "hello from shop" there, and its name read 127.0.0.2. Cut off: srv_two's agent killed (SIGKILL), its router left up. For 80 s, asked every 2 s, srv_two read offline, its router answered 200 for shop, the name still read 127.0.0.2 and nothing moved. Failed: the agent started again, then agent and router killed together. 24 s later, 30 s after the agent's last call, the name read 127.0.0.1 and the activity log said "started shop's production again on srv_one: srv_two stopped answering", once. srv_one claimed shop's rebuild a second later and built it, but could not start it while srv_two's container, still running on this one machine, held the cgroup the two share by name (a machine that fails takes its containers with it); once that container was stopped, srv_one served shop within 3 s. Then srv_two came back ("back online after 3 minutes", nothing of shop on it), and srv_one's agent, router, pasta and container were stopped at once, as a machine dies: 30 s later srv_two served shop from the build it had kept, with no rebuild, the name read 127.0.0.2, and the entry said "its agent has not called for 38 s and its router did not answer". The offline entry before it still says a failed server's apps "keep serving as they were": to be changed with the words of the offline entry | 2026-12-11 | Pass |
| 168 | A failed server's app with nowhere to go waits for a server the autoscaler adds (decision 0177): this build's control plane on Postgres, its name server on 127.0.0.1:5355, Hetzner's API answered by `tools/e2e/cloud.mjs`, and two servers on one machine, each a real agent and router at port 80 on an address of its own: srv_one at 127.0.0.1 (2048 MB) and srv_two at 127.0.0.2 (4096 MB), labelled `preview` ("no production; takes preview"). shop, a Procfile app from acme/shop, was placed on srv_one and answered 200 there. Hetzner connected in fsn1 with at most 2 servers ("about €9.02 a month at most: €4.51 each"); in the 44 s after, the autoscaler added nothing. srv_one's agent, router and container stopped at once, as a machine dies: 64 s later the activity log said "autoscaler: added srv_n5ten5cgjdwd1je7 in hetzner, near its limit: 1 of 2 servers", why "apps waiting for a server need 512 MB; apps set aside 0 of 4096 MB on active servers (0%)". That server's agent and router were started at 127.0.0.3 with 4096 MB nine seconds later: within 2 s shop answered 200 there, its name read 127.0.0.3, and the log said "started shop's production again on srv_n5ten5cgjdwd1je7: srv_one stopped answering" ("its agent has not called for 81 s and its router did not answer"), once. A minute later nothing more had been added and shop still answered at 127.0.0.3. The offline entry for srv_one still says its apps "keep serving as they were": to be changed with the words of the offline entry | 2026-12-11 | Pass, after a fix |
| 169 | The offline entry says what became of a server's apps (decision 0177): set up as for 167, this build's control plane on Postgres, srv_one at 127.0.0.1 (2048 MB) and srv_two at 127.0.0.2 (4096 MB), each a real agent and router at port 80; shop placed on srv_two and answering "hello from shop" there. Cut off (srv_two's agent killed, its router left up): 81 s later the log said "srv_two went offline: its apps keep serving as they were, and deploys to it wait until it is back", and shop still answered 200 at 127.0.0.2. The agent started again ("back online after 1 minute"), then the whole machine stopped at once: 30 s later "started shop's production again on srv_one: srv_two stopped answering", and 30 s after that "srv_two went offline and its router does not answer: any apps it ran were started again on the team's other servers"; shop answered 200 at 127.0.0.1. Then srv_one stopped the same way with no other server online: 55 s later "srv_one went offline and its router does not answer: its apps stay on it until it is back, or until another of the team's servers takes them", and `weft servers list` still placed shop on srv_one | 2026-12-11 | Pass, after a fix |
| 170 | A failed server shows nothing stale in the dashboard or the CLI (decision 0177): set up as for 169, the dashboard built and served by the control plane, GitHub's sign-in answered by `tools/e2e/github.mjs`, signed in as octocat, and `WEFT_UPTIME_VIA=http://127.0.0.2:80`. shop, placed on srv_two, answered "hello from shop"; the Servers page read srv_one "Runs nothing yet" and srv_two "Runs shop", "1 running". srv_two's machine stopped at once: 21 s later the log said "started shop's production again on srv_one: srv_two stopped answering" ("its agent has not called for 30 s and its router did not answer"), shop answered at 127.0.0.1, and 49 s after that "srv_two went offline and its router does not answer: any apps it ran were started again on the team's other servers". `weft servers list` read srv_two offline, 0 of 4096 MB, with no "1 running" (its last word, three minutes fresh, had said shop ran there), and the deployments shop running. The Servers page put "It takes no apps until it is back." over "room for 8 more productions or 16 more projects' previews" for srv_two: fixed, an offline server offers no room, and with the control plane built and started again the line was gone. Then srv_one's agent alone was killed, its router left up: 57 s later "srv_one went offline and its router does not answer: its apps stay on it until it is back, or until another of the team's servers takes them", while shop still answered at 127.0.0.1: only the address `WEFT_UPTIME_VIA` names is asked, so srv_one was judged on its agent's silence alone. The page read srv_one "Its apps keep serving while its router answers, and start on the team's other servers if it stops. Deploys to them wait until it is back.", "512 MB of 2,048 MB set aside", "Runs shop", and srv_two "It takes no apps until it is back.", "Runs nothing", at 1280 and 390 px, neither scrolling sideways | 2026-12-11 | Pass, after a fix |
| 171 | A failed server's activity says why its router was not reached (decision 0177): set up as for 169 (Postgres, the control plane with `WEFT_UPTIME_VIA=http://127.0.0.2:80`, srv_one's agent and router at 127.0.0.1 with 2048 MB). shop deployed onto srv_one answered "hello from shop"; then srv_two (127.0.0.2, 4096 MB) started, and srv_one's whole machine stopped at once. About a minute later the activity read "started shop's production again on srv_two: srv_one stopped answering" ("its agent has not called for 35 s and its router was not reached: 127.0.0.1 is a private or local address"), shop answered "hello from shop" at 127.0.0.2, and 44 s later "srv_one went offline and its router was not reached: any apps it ran were started again on the team's other servers" ("its agent has not called for 1 minute; 127.0.0.1 is a private or local address"): its router, at an address `WEFT_UPTIME_VIA` does not name, was never asked, where before this the entries said it did not answer. Then srv_two's machine stopped too, with nowhere left to go: "srv_two went offline and its router was not reached: its apps stay on it until it is back, or until another of the team's servers takes them" ("its agent has not called for 1 minute; could not connect: Connection refused (os error 111)"), the probe's own words | 2026-12-11 | Pass |
| 172 | An app moving onto a server that failed starts on another, and its move stops (decision 0177): this build's control plane on Postgres, its name server on 127.0.0.1:5355 publishing private addresses, and three servers on one machine, each a real agent and router at port 80: srv_one at 127.0.0.1 (2048 MB), srv_two at 127.0.0.2 (4096 MB), srv_three at 127.0.0.3 (2048 MB). shop, a Procfile app from acme/shop, deployed while srv_one was the only server, answered "hello from shop" there. `weft servers drain srv_one` moved it to srv_two, which had the most room: 10 s later srv_two answered "hello from shop" and the list read "srv_one forwards its requests until its names point at srv_two" (the move started, in its forwarding window). Then srv_two's agent, router, pasta and container were killed at once. Asked every 2 s: srv_one, still forwarding to srv_two, answered nothing in 2 s and the name read 127.0.0.2; 31 s later the activity said "stopped moving shop's production from srv_one to srv_two" ("srv_two failed: its agent has not called for 37 s and its router was not reached: 127.0.0.2 is a private or local address") and just after it "started shop's production again on srv_three: srv_two stopped answering", each once; the name read 127.0.0.3, srv_three (srv_one draining, so never chosen) answered "hello from shop" 2 s later, and srv_one answered 404 for shop, forwarding nothing more. Between 30 s and a minute of quiet srv_two still read "online" with "1 running" and 0/4096 MB placed; at a minute it read offline with nothing of shop, and 12 s later the activity said "srv_two went offline and its router was not reached: any apps it ran were started again on the team's other servers" | 2026-12-11 | Pass |
| 173 | A server quiet as long as a failover waits says nothing of its apps (decision 0177): this build's control plane on Postgres and two servers on one machine, each a real agent and router at port 80: srv_one at 127.0.0.1 (2048 MB), srv_two at 127.0.0.2 (4096 MB). shop, a Procfile app from acme/shop, was placed on srv_two, which had the most room, and answered "hello from shop" there 2 s after the deploy; `weft servers list` read srv_two "shop; 1 running". srv_two's agent, router, pasta and container were killed at once. 32 s later the activity said "started shop's production again on srv_one: srv_two stopped answering" ("its agent has not called for 37 s and its router was not reached: 127.0.0.2 is a private or local address"). At 35 s and at 48 s of quiet, srv_two read "online", 0/4096 MB, with no "1 running", where in 172 it still read "1 running" until it was offline; srv_one read "shop; 1 running", and the deployments list read shop running; shop answered "hello from shop" at 127.0.0.1. At a minute srv_two read offline, and the activity said "srv_two went offline and its router was not reached: any apps it ran were started again on the team's other servers". The activity also said "shop's production is down": the run's uptime probe asks 127.0.0.3 (`WEFT_UPTIME_VIA`), where no server ran this time | 2026-12-11 | Pass, after a fix |
| 174 | A busy production spreads to a quiet server and leaves it once calm (decision 0178): the e2e stack on Postgres (`WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh`), srv_a at 127.0.0.1 (2048 MB, 1 processor, apps in runc), and srv_b, a second real agent and router at 127.0.0.2 (2048 MB, 1 processor, plain processes). busy, a Node app from acme/busy whose `/burn` keeps a worker thread spinning and `/calm` stops it, was placed on srv_a beside shop. Its burn began at 09:20:19; at 09:24:02 the activity said "autoscaler: spreading busy's production from srv_a to srv_b", srv_a's apps "would use 82% of its 1 processor in 10 minutes, up from 81%, above 80%; srv_b is quiet and has room for it". The team has no bucket, so srv_b took a rebuild job of the same revision and built it (Node 26.15.0, npm install); its web process started at 09:24:00. Then `weft servers list` read srv_b "busy (spread from srv_a); 1 running", 512/2048 MB; `weft deployments list busy` "running on srv_a and srv_b"; Weft's DNS gave busy.weft.localhost and its preview name [127.0.0.1, 127.0.0.2], shop only 127.0.0.1; srv_a's router answered from its container, srv_b's from its own process; srv_b's table named both of busy's names with `spread_from: srv_a`. The dashboard at 1280 and 390 px read srv_b "Runs busy (spread from srv_a) 1 running" and busy "Running on srv_a and srv_b.", nothing sideways. Calmed at 09:27:30; at 09:31:58 "autoscaler: busy's production leaves srv_b" ("used no more than 30% of their processors in each of the last 3 minutes, and its requests are not rising"); srv_b read "(spread from srv_a, leaving)", the deployments "running on srv_a; srv_b leaving", DNS 127.0.0.1 alone, and srv_b's router still answered busy. At 09:42:33 srv_b ran nothing (0/2048 MB), its table and router no longer knew busy, DNS still gave 127.0.0.1 alone, and the dashboard showed busy on srv_a alone. busy has no crons or workers, so the run says nothing of them | 2026-12-11 | Pass |
| 175 | The edge passes a spread production to each of its servers in turn (decisions 0086 and 0178): the e2e stack on Postgres with this build's control plane, srv_a at 127.0.0.1 (2048 MB, 1 processor), a cloud connected to the Hetzner stand-in (`--max-servers 2`) and the two servers Weft made there run by hand as real agents and routers (plain processes, 1 processor each): srv_4ereh9m83swf65p3 at 127.0.0.4 (4096 MB), given the address of a server the autoscaler had removed while it sat idle, and srv_znq2tncc0wqvr2mj at 127.0.0.3 (3072 MB). `weft edge enable --cloud hetzner` gave 95.217.0.55 to srv_4ereh, srv_znq standing by. hot, a Node app from acme/busy, was placed on srv_4ereh; certificates for hot.weft.localhost came from the stack's authority. Its burn began at 10:54:50; at 10:58:49 the activity said "autoscaler: spreading hot's production from srv_4ereh9m83swf65p3 to srv_znq2tncc0wqvr2mj", serving by 10:59:41. Every connection one edge server passed to the other was then closed: "closed a connection ... passed on: its PROXY header is forged". srv_znq's routing table listed the removed server, with its key, ahead of srv_4ereh at 127.0.0.4, so it checked srv_4ereh's headers against a key nobody held, and signed its own for that key, which srv_4ereh refused. Fixed (be171c9): a routing table names one router per address, never a removed server, and of two at one address the one heard from last; with that control plane, connections through either edge server were answered by srv_znq's process and srv_4ereh's in turn. The cloud held at its limit, the autoscaler spread hot to srv_a too (srv_4ereh's pass then read `to 127.0.0.1, also [127.0.0.3], here`); srv_a's turns were closed, because on one machine srv_4ereh reaches 127.0.0.1 from 127.0.0.1, which is no edge server's address, so srv_a does not believe the PROXY header: a limit of the loopback setup, as servers have addresses of their own. The calm began at 11:08:53; at 11:12:31 "autoscaler: hot's production leaves srv_a" ("used no more than 30% of their processors in each of the last 3 minutes, and its requests are not rising"), both edge servers' passes dropped 127.0.0.1 (srv_znq `to 127.0.0.4, here`, srv_4ereh `to 127.0.0.3, here`), and four connections through each, at 11:13:22 and again at 11:16:54, alternated between the two processes, all answered. At 11:17:31 "hot's production leaves srv_znq2tncc0wqvr2mj": neither table passed hot, and connections through srv_znq were answered by its own leaving process, where no name or router sends to a leaving spread. Fixed in this change: an edge server whose spread starts or leaves passes every connection on to the servers serving it. With that control plane (11:20:58), srv_znq's table passed hot.weft.localhost and main--hot.preview.weft.localhost to 127.0.0.4 alone, and eight connections through either edge server were all answered by srv_4ereh's process. At 11:28:11 srv_znq's spread was gone: `weft servers list` named nothing under it, its table no route of hot's and the pass to 127.0.0.4 alone, its process had stopped, and eight more connections through either edge server were all answered by srv_4ereh's process. | 2026-12-11 | Pass, after two fixes: a removed server's key in the routing table (be171c9), and an edge server answering for its own starting or leaving spread |
| 176 | A deploy rolls across a spread, and a failed home's spread becomes its home (decisions 0039, 0177 and 0178): the e2e stack on Postgres with this build's control plane, srv_a at 127.0.0.1 (2048 MB, 1 processor, apps in runc) and srv_b at 127.0.0.2 (2048 MB, 1 processor, plain processes), no cloud, edge mode off; busy, shop and hot (Node apps) placed on srv_a. busy's burn began at 12:00:58; at 12:05:03 "autoscaler: spreading busy's production from srv_a to srv_b" (srv_a's apps used 88%, 98% and 99% of its processor), srv_b's router answering from its own build of the revision. srv_b's agent was then started with its git base at `http://127.0.0.1:9`, so the repository was out of its reach, and v2 pushed and deployed (12:05:51): live on srv_a at 12:05:57, srv_b's rebuild failed ("fetching the code failed: fatal: unable to access 'http://127.0.0.1:9/acme/busy.git/'"), and srv_b's router answered "busy v2 /, pid 20 in /weft/build", srv_a's process, sent on; srv_b's own process of the old revision was gone. With its git base back (12:06:28), the next ten-minute round rebuilt v2 on srv_b (12:10:21), which then answered from its own build folder. Meanwhile `weft deployments list busy` said "running on srv_a and srv_b" where srv_b ran none of v2. Fixed (dbd1c8b): with that control plane (12:10:50), srv_b's repository out of reach again, v3 deployed at 12:11:07 and live on srv_a at 12:11:09, srv_b sending it on; from 12:11:13 the list said "running on srv_a; srv_b sending on", and at 12:12:20 the dashboard at 1280 and 390 px "Running on srv_a; srv_b sending on.", srv_b "busy (spread from srv_a)", nothing scrolling sideways. In the 12:20 round srv_b rebuilt v3 (12:20:03) and answered "busy v3 /, pid 15396 in /tmp/wb-s/builds/prj_f0k2cfzvhdf161m5/rev_gxnvc2q7qftcpzh3", the list "running on srv_a and srv_b"; shop and hot had spread to srv_b too. Visitors then asked srv_b for busy, shop and hot twice a second, and at 12:22:17 srv_a failed whole: its agent and router killed, its three containers killed and removed. At 12:22:42 the activity said "kept busy's production serving on srv_b, its home now: srv_a stopped answering" ("its agent has not called for 37 s and its router was not reached: could not connect: Connection refused"), and the same for shop and hot; every name of theirs pointed at 127.0.0.2 alone, srv_b's routing table named them with no `spread_from`, and its processes were the same (busy pid 15396, hot pid 26526): nothing started again. All 906 visitors' requests, 12:22:06 to 12:24:48, were answered 200 by srv_b. srv_a's agent and router were started again at 12:23:22 with the same environment: it ran none of its old apps, and at 12:23:59 "autoscaler: spreading busy's production from srv_b to srv_a" (srv_b's apps would use 93% of its processor in 10 minutes, up from 66%); srv_a answered "busy v3 /, pid 20 in /weft/build", the list "running on srv_b and srv_a". Found: the log never said srv_a went offline or came back, and no alert was raised: it failed over at 37 s quiet and was calling again 77 s after its last call, before any half-minute look found it 60 s quiet, and a failover's entries are not alerts (task 304). | 2026-12-11 | Pass, after one fix: a deployment named a spread running none of it (dbd1c8b); a failed server back within about a minute raises no alert (task 304) |
| 177 | A failed server back within a minute is told offline, then back, and both are mailed (decisions 0074, 0100 and 0177): the e2e stack as for 176, with this build's control plane started at 13:07:29 with the environment the last one had; srv_a at 127.0.0.1 (apps in runc) holding nothing, srv_b at 127.0.0.2 (plain processes) running busy, shop and hot. `weft alerts add ops@example.test`, confirmed through the link the stand-in relay received (`weft alerts`: "ops@example.test confirmed"). At 13:09:06 srv_b failed whole: its agent, its router and every process its agent ran killed. At 13:09:39 the activity said "started busy's production again on srv_a: srv_b stopped answering" ("its agent has not called for 38 s and its router was not reached: 127.0.0.2 is a private or local address"), the same for shop and hot, and then "srv_b went offline and its router was not reached: any apps it ran were started again on the team's other servers" ("its agent has not called for 38 s; 127.0.0.2 is a private or local address"), mailed to ops@example.test ("Weft: srv_b went offline and its router was not reached"). srv_b was started again at 13:09:42, within the minute: at 13:09:59 "srv_b is back online after 58 s" ("its agent is calling again"), mailed too. Before this build neither was written: no look found srv_b a minute quiet (flow 176). `weft servers list` then: srv_a "busy, shop, hot; 3 running", srv_b none; srv_a's router answered all three from its containers ("busy v3 /, pid 20 in /weft/build"), and srv_b ran none of their processes. A first try of the script, which matched older "went offline" entries in the log, started srv_b again after 3 s: nothing was judged and nothing written, its apps started again on it. | 2026-12-11 | Pass |
| 178 | A request reaching a kept connection as the app closes it is sent again: this build's router and the one before it (the same tree with the router sending each request once, as before), each in front of an app on 127.0.0.1:18090 that answers the first request on each connection and closes the connection as the next arrives, unanswered (what Node does to a request that meets its keep-alive timeout), with a stand-in for the agent's socket answering the router's hello. 200 GETs one after another to ka.weft.test, then 20 POSTs with a body: the router before answered 100 of the GETs 502 and 10 of the POSTs, each logged "connection closed before message completed"; this build answered all 200 GETs 200, and the same 10 POSTs 502, never sent twice (the app read each once). A Node app with a keep-alive timeout of 30 or 100 ms, visited by 16 threads at pauses near it beside eight busy loops, gave no 502 to either router in 4,800 requests each: the race needs a busier runtime than one router's, as the features run beside four busy loops had (build-output.feature's /members answered 502, "connection closed before message completed"). | 2026-12-11 | Pass |
| 179 | A slow client holds no connection open (slowloris): this build's router and one from before it, each with a data folder routing sl.weft.test to a static build, a certificate for that name in its `certs` folder, and a stand-in for the agent's socket, on 127.0.0.1:18180 (HTTP) and 18443 (HTTPS), against ten clients at once, each given up after 60 s. The router before held open a plain connection that said nothing, one sending a request head a byte a second that never ended, a TLS connection that sent the first 20 bytes of its ClientHello, one that sent its whole ClientHello and never its last message, a head dripped over TLS, and a connection kept alive and idle after its answer on either listener: all still open at 60 s. Only a TLS connection that said nothing was closed, at 10.0 s. This build closed them at 30.0 s (plain, said nothing), 30.0 s (head never ended), 10.0 s (TLS, said nothing), 10.0 s (half a ClientHello), 10.0 s (handshake never ended), 30.0 s (head over TLS) and 30.0 s (idle after its answer, on each listener). Both answered a head sent a byte every 100 ms that ended within 6 s (308, to HTTPS), a request over TLS (200 `<h1>Slow</h1>`) and curl. | 2026-12-11 | Pass |
| 180 | No container reaches a cloud's metadata service (decision 0179): the e2e stack as for 177, with project meta (acme/meta, a bare repository on the stack) whose build runs `node ask.js` and whose server answers and logs every 3 s, each by a TCP connect alone to 169.254.169.254:80, which something answers in this sandbox (a Firecracker VM). On the agents before this build: on srv_b (plain processes) its build, its app, `weft run meta 'node ask.js'` and a request through the router all said "reached". srv_b drained, meta moved to srv_a (apps in runc): its build (15:04:08), its app (pid 20 in its container), the router (`meta: metadata reached`) and `weft run` all said "reached" too. srv_a's agent was sent SIGTERM at 15:04:39, gone at 15:04:55, and this build's agent started on the same data folder: it took meta over, logged no "could not refuse metadata again", and the same process (pid 20) logged "reached" at 15:04:56 and "EACCES" from 15:04:58 on. The router then answered `meta: metadata EACCES`, `weft run` printed `metadata EACCES`, and busy, shop and hot answered 200. In `weft run`, DNS still answered (`getent hosts registry.npmjs.org` through nameserver 169.254.1.1) and registry.npmjs.org answered 200. A redeploy's build said `metadata EACCES` (15:05:20), as did its app. Each of srv_a's four networks held 14 prohibit routes and kept its own `169.254.0.0/16` route. srv_b, undrained, was back online with nothing on it. | 2026-12-11 | Pass |
| 181 | A server's install carries an install key (decision 0180): this build's control plane on a database of its own on a throwaway Postgres, with no operator agent token, so agents call with their servers' keys. `weft servers connect 127.0.0.1`, then `weft servers install-script` twice: each script held a `wse1.` key (117 characters), the second stamped 9 ms later, and neither held a `wsa1.` key. This build's agent, started with the first script's key (`WEFT_RUNTIME=processes`, a data folder of its own): within a second it kept `server-key`, a `wsa1.` key of 103 characters, mode 600, and the server read online. The first install key then answered 401, "this install key for srv_07g90ebkrmr43029 has been used: the server has its own key now. If the server lost it, install it again", and the control plane logged "called with an install key its own key has replaced, refused"; the kept key answered 200. Installed again by hand (a new script fetched, the agent sent SIGTERM and gone, `server-key` removed, the agent started with the new key): it kept the same own key and stayed online, but logged "a new key for this server cannot be kept in .../server-key: No such file or directory": two of its loops, answered at once, wrote one `server-key.partial` each other's way. A test of eight calls handed the key at once failed in its first round ("File exists", "No such file or directory"); the agent now keeps a handed key one call at a time, and the test passes. With that agent, installed again five times in a row: each kept its own key, mode 600, with no warning. Then each of the eight install keys made so far, the second (fetched and never run) included, answered 401, the kept key 200, and the server read online. A ninth script, fetched and never run, answered 200 with the server's own key handed in `x-weft-server-key`, twice, and 401 1.6 s later, once the agent had called with its own key again | 2026-12-11 | Pass |
| 182 | Each agent makes a key pair and signs every call (decision 0181): this build's control plane on a database of its own on a throwaway Postgres, with no operator agent token, and between it and the agent a recorder that kept the newest signed claim. `weft servers connect 127.0.0.1`, then `weft servers install-script`: a `wse1.` key of 117 characters, and the script removes `call-key` with `server-key`. This build's agent, started with that key (`WEFT_RUNTIME=processes`, a data folder of its own): it kept `server-key` (a `wsa1.` key of 103 characters) and `call-key` (64 bytes), both mode 600, the install's row bound `ed25519:f87b…`, and the server read online. Sent straight to the control plane with the claim's body, each answered 401: the server's own key unsigned ("this call carries srv_hpvn5fxmzf9adzpv's key unsigned: the key opens nothing without the key pair its agent made when it was installed ..."), signed by another Ed25519 key pair made with openssl ("... signed with another key pair ..."), or with a signature that is not one ("this call's signature does not match the call and the key in x-weft-call-key ..."); the install key unsigned ("... this agent signs nothing, so it is older than the control plane. Install the server again with this control plane's release") or signed by another key pair ("... was first used by an agent with another key pair: someone else may hold a copy of the install. Install the server again"). The agent's own claim sent again answered 200 as it was, 20 s after it was signed; 401 with another path or a space before its body, and 401 335 s after it was signed ("... more than five minutes from the control plane's clock"). The agent restarted with the same folder and install key kept both files unchanged, signed with `ed25519:f87b…` and was answered. A second agent given a copy of `server-key` in a folder of its own made its own `call-key` and was refused on every call, each logged "called with its own key signed with another key pair, refused". Installed again by hand (a new script, the agent stopped, `server-key` and `call-key` removed, the agent started with the new key): it bound `ed25519:fbb2…` and the server read online; an agent in a fresh folder with the first install's key was handed no key and refused, "this install key for srv_hpvn5fxmzf9adzpv has been used: the server has its own key now. If the server lost it, install it again". The control plane logged every refusal but the unsigned install key's; it now logs that one too ("called with an install key unsigned, refused: its agent is older than the control plane"), seen on a control plane restarted on the same database, which the agent called again within seconds | 2026-12-11 | Pass |
| 183 | A custom domain another team holds moves to the team that proves it (decision 0182): this build's control plane on a database of its own on a throwaway Postgres (`WEFT_SECRET_KEY` set), its resolver the DNS stand-in (`tools/e2e/dns.mjs`, which now answers TXT records), and a second team, `team_other`, made as in flow 17 (a member `octocat` and a personal token in Postgres). octocat's `theirs` added `www.shop.example.com`; the operator's add to `shop` exited 6, "www.shop.example.com belongs to a project of another team. If the domain is yours, make the record TXT _weft.www.shop weft-verify=1679…f8f4 at the DNS provider for example.com, then add it again: it moves to shop", and the stand-in had been asked TXT for `_weft.www.shop.example.com`. Asked again, the same value; with a TXT set holding `v=spf1 -all` and another `weft-verify=` value, refused the same. With the value shown beside `v=spf1 -all`, the add succeeded: `shop` listed the domain, `theirs` none, the row in `domains` named `shop`, and octocat's `activity` read "weft: moved www.shop.example.com from theirs to a project of another team / that team proved in DNS that the domain is its own: _weft.www.shop.example.com holds its proof (decision 0182)", naming neither `shop`'s team nor the operator; the operator's log showed only its own add. octocat adding it back with the operator's record in place exited 6 with another value (`7b3f…70fb`); with the stand-in answering SERVFAIL for the name, 7, "... DNS could not be asked for the record TXT _weft.www.shop weft-verify=7b3f…70fb that proves it is yours: the resolver answered Server Failure", the domain still `shop`'s. `blog`, the operator's own other project, was refused "already belongs to shop: remove it there first". Restarted with a new secret key and the old one as `WEFT_SECRET_KEY_BEFORE`, octocat's record made before the change proved nothing and a new value was shown (`0852…f876`); with that one made, the domain moved to `theirs`, and the operator's log said it moved from `shop` | 2026-12-11 | Pass |
| 184 | Browsers are told to use HTTPS alone (decision 0183): this build's router on a copy of flow 179's site (`sl.weft.test`, its self-signed certificate), whose deploy sets `Strict-Transport-Security: max-age=31536000; includeSubDomains` on `/own(.*)`, HTTPS on 127.0.0.1:18543 and plain HTTP on :18280. Over HTTPS `/` answered 200 with `strict-transport-security: max-age=63072000`; `/own/page` answered 404 with the deploy's own value alone, one header; a name nothing serves (`nothing.weft.test`) answered 404 with `max-age=63072000`. Plain HTTP to `/cart` answered 308 to `https://sl.weft.test/cart` with none. The e2e stack's router, the build before (started 14:06), answered a preview over HTTPS with none. This build's control plane with `WEFT_PUBLIC_URL=https://cp.weft.test`: `/` 200, `/v1/auth/cli` 400, `/v1/openapi.json` 200, `/v1/projects` 401 without a token and 200 with one, each with `max-age=63072000` beside `nosniff`; restarted with `WEFT_PUBLIC_URL=http://127.0.0.1:4793`, `/` and `/v1/projects` carried `nosniff` and no `strict-transport-security` | Pass |
| 185 | Each caller of the API is held to a rate (decision 0184): this build's control plane in memory on 127.0.0.1:4790 with `WEFT_API_LIMIT=5/60`, `WEFT_TEAM_API_LIMIT=8/60` and `WEFT_SERVER_API_LIMIT=30/60`, a recorder on :4791 between it and the agent writing each answer's status and `Retry-After`. Started with `WEFT_API_LIMIT=ten/60` first, it stopped at once: "WEFT_API_LIMIT `ten/60` is not requests in seconds, such as 1200/60, or `off`", exit 1. Its first lines said "the API takes 5 a minute from each person and agent token, 8 a minute from each team's people and agent tokens together, 6000 a minute from each app's own key and 30 a minute from each server's agent (decision 0184)". Two agent tokens of the operator's team, `claude` and `codex`: claude's `weft deployments list shop` was answered five times; its sixth call, `weft deploy shop --branch fix/login`, exited 9 with "too many requests from agent token claude (tok_…) of the operator: the API takes 5 a minute from each person and agent token (decision 0184): try again in 12 seconds", curl's answer was `429` with `retry-after: 12` and `"code":"rate_limited"`, and shop had no deployment. codex was answered three times, the team's eighth, and its fourth exited 9 with "too many requests from team_default's people and agent tokens together: the API takes 8 a minute from each team (decision 0184): try again in 4 seconds". The operator's token was answered 20 times of 20. Once its wait was over, claude's deploy was made (`rev_yawnbwsgt1s36epn`, building; it failed later as the branch is not in the copy of the repository). A server connected as 127.0.0.1 (`weft servers connect`), its agent started by hand with its install script's key and sent through the recorder, its router on :18580: production built, and `/` with `Host: shop.weft.localhost` answered 200, "site v1". 30 background jobs queued, one attempt each: in 53 s the agent made 246 calls, 57 answered and 189 held back with `Retry-After` 1 or 2; 18 different calls were held back (15 of them delivery reports), each was answered on a later try, no delivery report was answered twice, all 30 jobs were `done` on their first attempt with 200, and the agent's log said nothing failed. Soon after, a whole half minute of its calls was answered with none held back. | 11 December 2026 |
| 186 | One app cannot fill its server's disk (decision 0185): this build's control plane in memory on 127.0.0.1:4790, a server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18680) keep their data on a 48 MB tmpfs, and shop's repository, whose app writes 1 MiB into `visits/` at each visit and says how many it keeps. The agent's first lines said it "keeps 10% of the space and 5% of the inodes of the disk /tmp/w186/a is on free for the apps it runs (WEFT_DISK_FLOOR)"; with `WEFT_DISK_FLOOR=ten`, then `60`, it stopped at once: "the disk floor is a percent of the disk from 1 to 50, like `10`". Production built and ran with 97.51% free and the 1 MiB reserve kept. Visits every 0.25 s: visit 43 was answered at 7.91% free and visit 44 503, "This app was stopped: it was filling its server's disk.", `cache-control: no-store`; the agent logged "7% of its space is free, and it keeps 10% free ... stopped prj_…/rev_h58fjdjne4j8mgwt, which was writing to its folder", wrote it in `filled-disk.json`, let go of its reserve (free 9.99%) and kept all 43 files; the project's log said "stopped this app ... Its files are kept; deploy again to start it". Read 1.5 s after the stop, `weft deployments list` still said running; it said failed, "its server stopped it: it was writing while the server's disk was nearly full. Deploy it again to start it", at the agent's next turn (a second stop, of v2 at 22:52:41, read failed by 22:53:05). The agent restarted: no app process ran and the visit was answered 503. A deploy of main made then failed: "this server's disk is nearly full: 9% of its space is free, and it keeps 10% free for the apps it runs (decision 0185)". 15 of the files removed by hand: free 39.16%, the reserve kept again; production's branch set to `v2` and deployed: running, "shop v2: 1 visits kept". The stopped revision stayed in `filled-disk.json` while main's preview still routed it, and went (`[]`) once main was deployed again. Its build made two hours old (`touch -d`) and the disk filled to 7.29% with a 14 MiB file: the agent logged "removed the build of prj_…/rev_h58fjdjne4j8mgwt, which nothing here runs", free went to 65.93%, no file of that revision was left beside the builds (its variables and log too), nothing was stopped and v2 still answered. Run first on the build before, this flow found two faults, fixed and tried here: measured only once under the floor, the app took the disk from 10.0% to 0% before the agent's second look; and its stop could not be written ("cannot write /tmp/w186/a/filled-disk.json: No space left on device"), so the app ran on. | 11 December 2026 |
| 187 | One share link revoked alone (decision 0186): this build's control plane in memory on 127.0.0.1:4790, a server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18780) keep their data on a 256 MB tmpfs (this sandbox's disk is under the agent's floor, decision 0185), and shop's `review` branch deployed. `weft share` while share links were off exited 6, "share links are off for shop: turn them on with `weft access allow shop share-links`". Once on, it printed the link and "Revoke it alone with `weft share-links revoke shop shl_…`; stop every link at once with `weft access deny shop share-links`." Two more links, A and B: with no link the preview answered 401; browser a opened A and browser b opened B, each 303 then 200, "shop review". `weft share-links list shop` showed all three, "made by the operator's token 0s ago, runs out in 2 days". `weft share-links revoke shop <A>` said "routers refuse it from their next refresh, within seconds, in browsers that already opened it too"; browser a, holding A's cookie, was refused 10 ms later (401, sent to sign in), browser b was still answered 200, A opened afresh in a new browser was refused (401, "This share link does not work: it ran out, it was revoked, ...") and B opened afresh was let in. The router's `routes.json` named A's id under shop's access. Revoking A again said "already revoked by the operator's token: nothing changed.", exit 0; an unknown id exited 5, "shop has no share link shl_nothing: its links are listed by `weft share-links list shop`". The list then said "; revoked by the operator's token 0s ago" beside A, and `weft activity` showed `share_links.revoke` (twice) and `share.create` (three times). An agent token reaching shop's previews alone listed the links (exit 0) and was refused revoking B (exit 4, "this token reaches the previews of shop only: this changes or reads production..."); b was still let in. The router restarted (SIGTERM): a 401, b 200, A opened afresh 401. `weft access deny shop share-links`: b 401; allowed again: b 200, a still 401. `weft logs shop` named each link by its id: "allowed share link shl_agrh… from 127.0.0.1 at review--shop.preview.weft.localhost: 2 requests", B's 6 before the restart and 2 after, beside "refused a request with no session or token" (3 and 3) and "refused a share link that does not work" (1 and 1). The run before, on the build without the fix here, found the router restart had lost every access line of the minute it stopped in (only the second router's three lines were logged): a router now keeps that minute's lines as it stops, and the next router's join them. | 12 December 2026 |
| 188 | One share link revoked from the dashboard (decision 0186): set up as for 187, on 127.0.0.1:4792 with the dashboard built from this tree and served by the control plane, GitHub's sign-in answered by `tools/e2e/github.mjs`, and octocat added as a member; the router on :18782. Share links on; link A made with `weft share shop --branch review --days 2`. Signed in as octocat in Chrome (Playwright), Manage beside Share links on shop's Access tab opened the list and the form; link B made there for `review`, 3 days, read "Anyone with this link can open the preview for 3 days." Browser a opened A and browser b opened B (curl, each 303 then 200, "shop review"). The row read "On: 2 links open previews for anyone who has them, each until it runs out.", and the list "review · made by octocat just now · runs out in 3 days" and "review · made by the operator's token just now · runs out in 2 days", each with Revoke, at 1280 and 390 px, neither scrolling sideways. Revoke beside B opened "Revoke shl_…?" saying "Whoever has this link can no longer open review's preview of shop, from each router's next refresh, in browsers that already opened it too. shop's other links go on working. This cannot be undone.", its button shut until B's id was typed. Once it closed, B's row read "revoked by octocat just now" with no Revoke, the row "On: one link opens a preview for anyone who has it, until it runs out."; browser b was refused 11 ms later (401), browser a still answered 200, B opened afresh was refused (401, "This share link does not work: ...") and A opened afresh let in. `weft share-links list shop` said "made by octocat 4s ago, runs out in 3 days; revoked by octocat 1s ago" for B, revoking B again "already revoked by octocat: nothing changed.", and `weft activity` showed octocat's `share.create` and `share_links.revoke` | 12 December 2026 | Pass |
| 189 | Production's own key rotated alone (decision 0187): this build's control plane on Postgres (127.0.0.1:4790, a database of its own), a server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18980) keep their data on a 256 MB tmpfs, and shop, a Procfile app from acme/shop that queues a job with its `WEFT_TOKEN` at `/queue` and writes down, for each delivery, whether it carried its own key (each key named by its kind and a digest's start, never itself). Deployed: the app's key `wak1`; `weft app-key show shop` said "shop's production key (WEFT_TOKEN) was never rotated. Production holds the key now in use."; `/queue` was answered 200 and its delivery carried the app's own key. `weft app-key rotate shop` (23 ms) said the old key is refused from now on and "Deploying production again (rev_99sr…, main at 23d7681…) so its app is given the new key"; that same moment the old key was refused on `jobs.enqueue`, 401 "shop's production key (WEFT_TOKEN) was rotated, so this one is refused: production's app is given the new one as it is deployed again", and so was the app's own `/queue`. 5 s later the new deploy served with a `wak2` key; `/queue` 200, its delivery with the app's own key, and `show` said "rotated by the operator's token 4s ago. Production holds the key now in use." A job queued with a 20 s delay, then a second rotation: the job was delivered after it, to the newest deploy, with that deploy's own key. `weft rollback shop` to the deploy given the first rotation's key: `show` said "Production holds a key rotated since, which is refused: its app queues no job and keeps no blob until production is deployed again", its `/queue` 401, and a job queued by the operator was still delivered to it with its own key. An agent token reaching shop's previews read the key's standing (exit 0) and was refused rotating it (exit 4, "this token reaches the previews of shop only ..."); the app's own current key was 403 on both routes ("an app's key (WEFT_TOKEN) may only queue background jobs and keep blobs for its own project"). A production token's `weft promote` back to the newest deploy: "Production holds the key now in use.", `/queue` 200. `weft activity` listed both `app_key.rotate`s, the rollback and the promote. `weft mcp` listed `get_app_key` and `rotate_app_key`, and each answered for shop, the rotation with its redeploy. The control plane restarted on the same database after a third rotation: the key before it still 401, the app's `/queue` 200, `app_key_rotations` one row and `app_key_given` four. `weft app-key rotate nothing` exited 5. | 12 December 2026 |
| 190 | Production's key rotated from the dashboard (decision 0187): this build's control plane on Postgres (127.0.0.1:4796, a database of its own) serving the dashboard built from this tree, GitHub's sign-in answered by `tools/e2e/github.mjs`, one server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18990) keep their data on a tmpfs, and shop from acme/shop, the app of 189, deployed by the operator, with octocat a member. Signed in as octocat in Chrome, the Settings tab's last line, at 1280 and 390 px with nothing scrolling sideways, said "Production key · Never rotated. Production holds the key now in use." with a Rotate button, drawn as every confirm's is. Rotate opened "Rotate shop's production key?", which said the key shop's production app was given as `WEFT_TOKEN` is refused at once and production deployed again, its "Rotate shop" shut until `shop` was typed and marked for a person with those words; typed and rotated (answered in 109 to 133 ms), the line said "Rotated by octocat just now. Production holds a key rotated since, which is refused ..." under "Rotated shop's production key: the old key is refused from now on. Deploying production again (`main` at `23d7681`) so its app is given the new key. Jobs already queued are still delivered." This app builds in no time: the first rotation's deploy served before the next request reached the app. So for the second the agent was stopped (SIGSTOP) first: the app's `/queue` was refused 401, "shop's production key (WEFT_TOKEN) was rotated, so this one is refused: production's app is given the new one as it is deployed again", while `/` still showed the key before; the agent let go, the new deploy served 218 ms later with a new key and `/queue` was answered 200. Read again, the line said "Rotated by octocat 5 seconds ago. Production holds the key now in use." at both widths; `weft app-key show shop --json` said 2 rotations, by octocat, production holding it; `weft activity` listed both, "octocat: app_key.rotate". The branch and commit, drawn as code inside brackets, read badly and are on the Deployments tab: the notice now says "Deploying production again so its app is given the new key.", as the Variables tab's does, which a third rotation, with the dashboard built again, showed. | 12 December 2026 |
| 191 | A job's delivery that meets a kept connection closing (decision 0057): this build's control plane on Postgres (127.0.0.1:4798, a database of its own), a server connected as 127.0.0.1 whose agent (apps as plain processes) keeps its data on a tmpfs, its router on :18991, and shop from acme/shop, an app that answers the first request on each connection, keeps the connection and closes it, unanswered, as the next request arrives (what Node does at its keep-alive timeout), writing down every request with its connection. First under the router built from `main` before this change: a visitor's GET answered 200 (connection 3), then `weft jobs enqueue shop --path /api/email --payload '{"to":"ada"}' --attempts 2`: its first delivery reached connection 3, was closed unanswered and answered 502, the router logging "connection closed before message completed"; the second, on connection 4, was answered 200, and `weft jobs list` said "done, 2 of 2", 10.3 s after it was queued. Then this build's router in its place (stopped, started on the same port): a visitor's GET (connection 6), then the same job: its delivery reached connection 6, was closed unanswered, and was sent again on connection 7 with its 12 bytes, attempt 1, answered 200; "done, 1 of 2", 29 ms after it was queued, nothing in the router's log. Under both, a visitor's POST with `x-weft-job-id: bgj_forged` on a kept connection reached the app once and was answered 502 ("This app is not answering. It may be restarting: try again."). | 12 December 2026 | Pass |
| 192 | What a container may not ask the kernel for (decision 0188): this build's control plane on Postgres (127.0.0.1:4797, a database of its own), a server connected as 127.0.0.1 whose agent runs as root with runc 1.3.4 (apps and builds in containers, "frozen apps are stopped, and started afresh when woken": this sandbox's root lacks `CAP_SYS_RESOURCE`), its data on a tmpfs, its router on :18992, and shop from acme/shop: a Procfile whose release phase and web process (a Python server that runs it on each GET) both run probe.py, which asks the kernel for `unshare(CLONE_NEWUSER)`, `keyctl`, `bpf` and `clone3`, then starts a thread. On the machine itself, as `nobody`: "unshare(CLONE_NEWUSER) ok, keyctl ok, bpf EPERM, clone3 EINVAL". `weft deploy shop`: running, "runs: a web process". `weft logs shop`, the release phase in its build container: "probe as uid 65534: unshare(CLONE_NEWUSER) EPERM, keyctl ENOSYS, bpf ENOSYS, clone3 ENOSYS, a thread started". The app through the router (`Host: shop.weft.localhost`): the same line. `weft run shop "python3 -I probe.py"`: the same line. The app's processes read `Seccomp: 2`, `Seccomp_filters: 1` in `/proc/<pid>/status`. The test that tries it from a build fails against the profile before (keyctl, clone and unshare answered) and passes with this one; CRIU's own tests cannot run here (no `CAP_SYS_RESOURCE`) and run on CI. | 13 December 2026 | Pass |
| 193 | A server's install checks Weft's signature on the release (decision 0189): this build's control plane and weft command built with a test release key (openssl's Ed25519, `WEFT_RELEASE_PUBLIC_KEY`), in memory on 127.0.0.1:4790, `WEFT_RELEASES_URL` a release served over HTTP on 127.0.0.1:4791, signed as the Release workflow signs one. `weft servers connect 127.0.0.1`, then `weft servers install-script`: a script of 581 lines whose line 216 is `fetch_release "$release" "$archive" "$tmp" "<the test key>"`, the line before its `tar -xzf`, with `openssl` among its packages. The script's own release section and its lines from `tmp=` to that call, run in bash (nothing installed): Weft's release went on with the archive, `SHA256SUMS` and `SHA256SUMS.sig` fetched, exit 0; an archive of a mirror's own with sums rewritten to match it, the signature as it was, said "http://127.0.0.1:4791/v0.1.0/SHA256SUMS is not signed with Weft's release key: nothing was installed", exit 1, as did those sums signed with another key; with no signature at all, "http://127.0.0.1:4791/v0.1.0 has no SHA256SUMS.sig to check against Weft's signature: nothing was installed", exit 1; Weft's signed sums with the mirror's archive, "... does not match http://127.0.0.1:4791/v0.1.0/SHA256SUMS: nothing was installed", exit 1; Weft's release again, exit 0. The control plane built again with no key wrote `fetch_release ... ""`, which said "this control plane was built without Weft's release key: SHA256SUMS alone checks the release" and went on with Weft's release, and refused the mirror's archive against Weft's sums | 2026-12-13 | Pass |
| 194 | The API's refusals and secret reads in the activity log (decision 0190): this build's control plane, in memory on 127.0.0.1:4790, and weft command. `weft projects create shop`, then an agent token for shop's previews (`weft tokens create --name claude --project shop`). With it, `weft env set shop API_URL ...` three times, each exit 4 with "this token reaches the previews of shop only: this changes or reads production. Make a token with `--reach production` for that", then `weft rollback shop`, exit 4, and `weft env list shop`, exit 0; then `weft mcp` with the same token, whose `set_env` answered `isError` with the same words. The operator set the variable and ran `weft env pull shop --environment production` and `weft env list shop`. `weft activity`: "the operator's token: env.pull /v1/projects/shop/env/values/production", the operator's env.set, "agent token claude (tok_…) of the operator: projects.rollback /v1/projects/shop/rollback (refused)" and "... env.set /v1/projects/shop/env/API_URL (refused)", each with the refusal's words on the line below, once each though env.set was refused four times (three from the command, one through MCP), and no `env.list`; no value of the variable anywhere in it. 61 s later the agent token's env.set was refused again and written again: two such lines. `weft activity --json` gave the refusals `done: false` and the pull `done: true` | 2026-12-13 | Pass |
| 195 | The dashboard's activity log marks refusals and says who read a secret (decision 0190): this build's control plane, in memory on 127.0.0.1:4795, serving this tree's `web/dashboard/out`, signing in through the GitHub stand-in (`tools/e2e/github.mjs`). The operator added octocat, made shop and an agent token for its previews; with it, `weft rollback shop` and `weft env set shop API_URL ...` twice, each exit 4; the operator set the variable, ran `weft env pull shop --environment production`, connected a server (203.0.113.7) and read its install script. `weft activity` had the rollback and one env.set refused (the second within the minute not written), the pull and the install script's read. The Team page's Activity tab, octocat signed in, at 1280 and 390 px, listed in 144 and 113 ms: "the operator's token read srv_…'s install script", "... read shop's production variables", "agent token claude (tok_…) of the operator set API_URL on shop" and "... rolled shop back", each with a red "refused" badge and the refusal's words below it, and nothing scrolled sideways at either width | 2026-12-13 | Pass |
| 196 | The hosted plan through every standing, by Stripe's webhook (decision 0125): `tools/stripe-test.sh` with its Stripe calls pointed at the stand-in (`tools/e2e/stripe.mjs` on 127.0.0.1:4782, its webhook signed with a secret of the run's own; this sandbox cannot reach Stripe), this build's control plane on Postgres (127.0.0.1:4781, a database of its own), the router on :8181 and agents srv_one (2048 MB), then srv_two and srv_three (64 MB each), apps as plain processes. Every step of `specs/features/stripe.feature` held: no plan and free to deploy; the site live, then a deploy refused with exit 8 naming `weft billing checkout` while the site served; paid at the checkout link, "on: 1 server, $5.00 a month" within a second and a deploy built; two more servers called in and the quantity at Stripe followed in 28 s, with one proration of 300 cents, and "on: 3 servers, $8.00 a month"; past_due read as "on, but the last payment failed: Stripe is trying again" and a deploy still built; paid again, active; cancelled, "lapsed: new deploys and servers wait for a card (weft billing checkout)", a deploy refused, the site serving; paid at a new link for the same customer and a deploy built; the cancelled subscription's late `customer.subscription.deleted`, signed with the run's secret, answered 200 `ignored` with the plan still on, and one signed with another secret answered 400; the activity log held "plan on: 1 server, $5.00 a month", "the last payment failed: Stripe is trying again", "plan lapsed: new deploys and servers wait for a card" and "plan on: 3 servers, $8.00 a month", once each; the portal link was the stand-in's. Against Stripe itself (the vendors workflow's `stripe` job): not yet run, as the repository has no `WEFT_STRIPE_TEST_KEY` (run 49412371067 stopped there, naming it) | 2026-12-14 | Pass against the stand-in |
| 197 | What production is served by while its server builds the preview it was pointed at (decision 0222): `tools/e2e/promoted.sh`, this build's control plane in memory, srv_a labelled `prod` and srv_b `preview`, each with a router, apps as plain processes, shop's build held to 10 s, and a visitor asking production ten times a second. v2, built on srv_b, promoted: "srv_a serves it once it has its build" and not "now serves", and every request answered, by v1 and then by v2; `weft rollback shop`: "now serves", v1 at once, 41 of 41; v3, which srv_a could not build, promoted: "srv_a could not build it and tries again; until it can, it goes on serving rev_…" with why ("`npm run build` exited with 1: the registry refused shop's packages") in `weft deployments list`, once in the activity log and in the dashboard's Deployments tab at 1280 and 375 px, v1 served throughout, and v3 once srv_a could build it: 859 of 859; v4 promoted and shop made private 2 s later: 404 to the next request, and v4 to nobody | 2026-12-22 | Pass |
| 198 | A promoted preview built again as production's (decision 0248): `tools/e2e/promoted.sh` (every request answered 200 through a promote, a rollback, a promote whose build srv_a refused and one asked again, 356 of 356, and 404 once shop was private), then `up.sh`'s stack with Postgres and acme/shop. `weft promote shop <the preview>`: "building feature/login again as production's"; once live, production's GREETING, and a queued job "with its own key", where it was "another key" before. The app's own enqueue 200 with production's key, 403 with the preview's. `weft app-key rotate shop` deployed feature/login again: the old key 401, the new 200, the next job "with its own key"; after `weft rollback shop`, "holds a key rotated since". The preview kept its own address. One deployed from a folder was refused, with what to do. Production pointed at the preview itself in the database, as before: `weft app-key show` said it holds no current key, and promoting it again ended that. The Deployments tab at 1280 and 375 px, nothing sideways. Apps as plain processes | 2026-12-23 | Pass |
| 199 | An app moves off a full server onto an empty one to even them out (decision 0246): the e2e stack on Postgres (`WEFT_RUNTIME=processes WEFT_E2E_MEMORY_MB=1024 WEFT_E2E_HTTPS=1 WEFT_PUBLIC_ADDRESS=127.0.0.1 tools/e2e/up.sh`), shop and site filling srv_a, and srv_b (2048 MB), a second real agent and router at 127.0.0.2, empty; Hetzner's stand-in connected with `--max-servers 2`. In `dry-run` the activity said "would move an app off srv_a to srv_b" and nothing moved. Turned on at 14:26:30, by 14:27:00 "moving shop's production from srv_a to srv_b", "srv_a has 100% of its memory set aside and srv_b 0%: moving an app evens them out"; by 14:27:12 it was handed over (512/1024 and 512/2048 MB). Both apps were asked every second for 7.5 minutes, at srv_a's router throughout and at whichever address Weft's DNS gave: all 456 requests each at srv_a and all 453 each by DNS were answered 200, shop's slowest in 10.2 s, held while it changed servers. Past the cooldown nothing else moved | 2026-12-23 | Pass |
| 203 | Apps spread over three servers at the limit, and deploys that do not wait (decisions 0246, 0094 and 0247): `tools/e2e/spread.sh`, main at e8d24a8f on Postgres, three servers in the Hetzner stand-in with `--max-servers 3`, each a real agent and router, moto's bucket. Two servers with four productions each and one with none: autoscaling moved two apps, five minutes apart, to 1536, 1536 and 1024 MB of 2048, and then nothing in half an hour. Two new apps deployed at once: both builds began after 0.6 s, on two servers. An app whose server was at a build of a minute: built on another server after 0.5 s and put live by its own; without a bucket after 60.3 s, once the long build was done. All 18,507 requests, one a second for each app, answered 200. The empty server labelled `preview`: nothing moved in twelve minutes. v0.1.11: both new apps on one server, the second's build after 21.3 s, and the app behind the long build after 60.7 s | 2026-12-24 | Pass |
| 204 | An operator has the control plane's own log lines in PostHog (decision 0262): the e2e stack on Postgres, its control plane given the PostHog stand-in and `WEFT_POSTHOG_LOGS=1 WEFT_POSTHOG_LOGS_LEVEL=info`. It said where the lines go and from which level, and named the host for both. The tables `env_vars` and `domains` renamed away, `weft env set site SECRET_WORD zebrafinch`, `weft env list site` and `weft domains add site www.zebrafinch.com` were each answered 503: three `$exception`s and three lines "a request failed", each pair under one `request_id`, the line with `error="variables are unavailable right now: error returned from database: relation [quoted] does not exist at line 1449"`, where the log has the table's name. A deploy of a branch that does not exist: the line "failed" came without why, which the log has. `zebrafinch` and the branch's name were in nothing the stand-in took. The stand-in stopped: the API answered in 8 to 12 ms, and the log said once "log lines were dropped, not sent to PostHog lines=3 why=the control plane's log lines were not taken: io: Connection refused (os error 111)". With another key it said the same with "PostHog answered 401", and that line was not sent. With `WEFT_POSTHOG_LOGS=0` nothing came. `yes`, `1` without a key and the level `debug` each stopped the start, naming the setting | 2026-12-24 | Pass |
| 205 | A team is told once that a release broke its apps, and which (decision 0069): the e2e stack on Postgres with `WEFT_RELEASE_VERSION` set, a server played with `curl` on `/v1/agent/claim`, since no agent says it yet, and `zebrafinch`, a project of another team, put in the database. The server took 1.4.0, ran it and said that it broke the apps of shop, api, zebrafinch and shop again: told `go_back`, twice, and `weft activity` said once "srv_w1 goes back to the Weft release it ran before 1.4.0", with "shop, api and 1 more answered before it took 1.4.0, and have not for ten minutes since". On 1.7.0, with an address confirmed, six such claims at once: all six told `go_back`, one entry, one mail. `weft agents rollout` said "3 app(s)" and named none; zebrafinch was in no log of the stack, no mail and no entry | 2026-12-24 | Pass |
| 206 | A branch's preview removed by hand (decision 0258): `tools/factory/stack.sh up` on Postgres, apps as plain processes, shop from acme/shop with a branch `feature/login`. Deployed twice and promoted, so production served its own build of it. `weft previews remove shop feature/login` said "2 deployments."; its address, opened with a bypass token, was 404 within 0.15 s, the server ran no process of it, and production answered as before. The list had both as `removed`, "removed by the operator's token", with no address, and `weft deployments logs` gave 16 lines of each. Promoting either was refused; `weft rollback shop` served main's again; deployed again, the branch answered at the same address. Asked twice: "was removed already.", exit 0. main: exit 6; a branch never deployed: exit 5; an agent token of another project, and a previews token for main: exit 4. With `develop` as the production branch, the previews token removed main's: "stays for production", and production's row was as before. Frozen, then removed: out of the agent's `frozen.json`, 404. By MCP `remove_preview`: the comment on pull request 7 went from "Ready" with the link and the smoke test to "Removed", with no address. Taken down: removed, a deploy still refused. The Team page's activity at 1280 and 375 px: "removed a preview of shop" over the branch, nothing sideways | 2026-12-24 | Pass |
| 207 | A new project's first deploy, on a server whose resolver does not know the name yet (decision 0210): the e2e stack on Postgres with `WEFT_PLATFORM_DOMAIN=apps.example.com`, HTTPS on, an ACME directory nothing answers at and no `WEFT_ACME_ROOT`. The control plane's log said `a name is published` for site's production and preview names at 16:56:20, and the router's said at 16:56:30 that the authority could not be reached and that it tries again in a minute; `weft servers diagnose srv_a` calls such a name `refused`. On main at 90945bc2 the same walk said "waiting for DNS to resolve before asking the authority", and an hour to go | 2026-12-24 | Pass |
| 208 | Servers installed, installed again and removed after Weft gave up its SSH key (decision 0251): `tools/e2e/up.sh` on Postgres with no srv_a, its control plane given a signed release and no operator agent token, a real sshd on 127.0.0.1:2223 and a user, `wefttest`, with a key of their own. Installed over SSH and by the script, Weft's line was gone within 25 s of the agent's first call, the user's own as it was, the agent online, and a folder deployed with no key held answered 200. With `--keep-key`, at the connect and at the install, the line was there 33 s and more after the agent called. After an install that failed (no release to fetch, exit 7) the line stayed, also where the server's earlier agent went on calling, and the next install needed nothing new. With no key, `install` exited 6 and named `rotate-key`; the new key was still there 35 s later, the install worked, and the key went again. `remove` named `sudo weft-uninstall`, which took Weft off but for four small settings files. The control plane stopped between the install and the turn: the key went 1 s after its start. sshd stopped: the key was forgotten, and `weft activity` named the line. The Servers and activity pages after each at 1280 and 375 px: right, no sideways scroll | 2026-12-24 | Pass; two small faults are issues of their own |
| 200 | Every app answers at the edge address while agents are cut off (decision 0086): `tools/e2e/edge.sh`, this build's control plane on Postgres, three servers in the Hetzner stand-in, each a real agent and router in a network of its own, one app on each, asked over HTTPS every second. The holder's and the standby's agents cut off for four minutes: nothing moved. For longer than five: the third server took the address and, its own agent cut off at once, passed on for the other two. All agents back: nothing moved. 828 of 828 requests for each app answered, and the access logs name the visitor. The holder and the standby stopped altogether, run five times: the third took the address after 85 s and its own app answered at once; the other two, started there after 35 s, had no certificate until 48 s after the move (#477) | 2026-12-23 | Pass but for the last, a fault that is open as #477 |
| 201 | An app deployed from a folder moves and fails over (decision 0096): this build's control plane in memory, a moto bucket, srv_a at 127.0.0.1 and srv_b at 127.0.0.2, each a real agent and router, apps as plain processes, each project's branch holding another app than the folder. shop, from a folder, on srv_a; `weft servers drain srv_a` with a visitor there ten times a second: 132 of 132 answered 200 "shop, from my folder", srv_b's log "took the build from the team's bucket: nothing was cloned or built". Deployed anew on srv_b, whose agent, router and apps were then killed: srv_a answered the new one 43 s later. blog, its build deleted from the bucket, then srv_a drained: within a second `weft activity` said "stopped moving blog's production to srv_b: it stays on srv_a", as "the bucket does not hold it", and srv_a went on answering. Neither agent cloned anything | 2026-12-23 | Pass |
| 202 | An account at its limit says why its apps stay (decision 0254): the e2e stack on Postgres (`WEFT_RUNTIME=processes WEFT_E2E_MEMORY_MB=2048 tools/e2e/up.sh`), shop and site on srv_a, srv_b (4096 MB), a second real agent, empty; Hetzner's stand-in connected with `--max-servers 1` and one server made. With srv_b labelled `build`, `weft clouds list` said "srv_b has 100% of its memory free, and nothing can move there." and that it only builds; labelled `preview`, with a domain on srv_a's address and site's preview deployed from a folder, the domain, the label and the folder. `--json` had the same list. Labelled `prod,preview` it said nothing; with autoscaling off, that alone. An agent started as the server Weft made (300 MB) and one production more than fits: `weft activity` had "held at the limit of 1 server in hetzner" with the same sentences. The Servers page in Chrome at 1280 and 375 px, with one reason and with three, a domain of 59 characters among them: nothing scrolled sideways. The drain is named only where it empties the server: walked again on 2026-12-24 with srv_b labelled `preview` and a domain on shop, the line ended "and no other server takes productions.", with no drain in it, and `weft servers drain srv_a` was refused (exit 6: "site's production fits on no other server"); labelled `prod,preview`, with a domain on site too, it named that drain, which then moved both, named the record to change and left srv_a at 0/2048 MB | 2026-12-24 | Pass |

### 1. A static site

```sh
$W projects create site --repo acme/site && $W deploy site && ready site
r site.weft.localhost / -i                 # 200, x-weft-e2e: site, "site v1"
r site.weft.localhost /about               # the about page (clean URLs)
r site.weft.localhost /old -i              # 308 to /about; /about.html also 308s to /about
r site.weft.localhost "/_vercel/image?url=%2Fphoto.png&w=64&q=75" -H "Accept: image/webp" -D - -o /dev/null
                                           # 200 image/webp; w=65 (not in images.sizes) is 400
```

### 2. A Node server

```sh
$W projects create shop --repo acme/shop && $W env set shop GREETING hello && $W deploy shop && ready shop
r shop.weft.localhost /cart                # "shop v1 greeting=hello path=/cart"
sleep 70 && $W logs shop                   # "GET /cart" under web; "GET /api/tick answered 200" under cron
node tools/e2e/ws.mjs shop.weft.localhost /live ping "and again"
```

`tools/e2e/ws.mjs` is a WebSocket client as a browser speaks it (a checked handshake, masked text frames) over a raw socket to
the router at 127.0.0.1:8080, since `*.weft.localhost` does not resolve here and a browser's WebSocket cannot set
`Host`: "HTTP/1.1 101 Switching Protocols (accept checks out)", then "shop v1 heard: ping" and "shop v1 heard: and
again", and `$W logs shop` has "socket opened at /live". The shop app answers WebSockets with plain `http` and
`crypto` (`tools/e2e/repos.sh`). Before this the router dropped `Upgrade` as a hop-by-hop header, so no WebSocket
reached an app. Last run 3 December 2026.

### 3. A protected preview

Push a `feature/login` branch to `$WEFT_E2E/git/acme/shop.git`, then:

```sh
$W env set shop GREETING "hello preview" --environment preview
$W deploy shop --branch feature/login && ready shop
r feature-login--shop.preview.weft.localhost / -i         # 401: no sign-in
B=$($W bypass create shop --json | jq -r .token); sleep 6  # a token reaches the router with its next refresh
r feature-login--shop.preview.weft.localhost / -H "x-weft-protection-bypass: $B"   # the preview, its own variable
$W access allow shop share-links && $W share shop --branch feature/login --days 1  # follow the link: 303, cookie, preview
```

The first run found two bugs, both fixed with a test: the bypass cookie was always `Secure`, so a router
serving plain HTTP never got it back, and a one-day share link said "for 0 days".

### 4–6. Rollback, a custom domain, a signed push

```sh
$W env set shop VERSION v2 --environment production && $W deploy shop && ready shop
r shop.weft.localhost /                    # v2
$W rollback shop; sleep 6; r shop.weft.localhost /         # v1, its own variables as built
$W promote shop <v2 id>; sleep 6; r shop.weft.localhost /  # v2 again
$W domains add shop shop.example.test; sleep 6; r shop.example.test /
```

A rollback holds (decision 0040): with v2 live, stop the agent (`pkill -x weft-agent`), set
`VERSION v3`, `$W deploy shop`, then `$W rollback shop`. Start the agent again (its line in `tools/e2e/up.sh`): it
builds v3, which stays a ready deployment while production keeps v1, and `deployments list` ends "production was
rolled back: new deploys wait until you promote one". `$W promote shop <v3 id>` serves v3, and a v4 deploy then
goes live on its own. A rollback takes about four seconds to serve, starting the old revision's process (#52).

Push a commit to `acme/site`, then send GitHub's delivery signed with the webhook secret (`openssl dgst
-sha256 -hmac`): the answer names the new deployment; the same delivery again answers `"deployments":[]`; a
wrong signature is 401.

### 7–8. The control plane down, then back on Postgres

Stop `weft-control-plane`: both apps still answer through the router, the preview still answers 401, and the
CLI says it cannot reach the control plane. Start it again with `WEFT_FREEZE_PREVIEWS_AFTER=1`: projects and
deployments are all there. After a minute idle the preview's process stops; a request without sign-in does not
wake it; one with a bypass token wakes it (222 ms on the last run).

Last run 7 December 2026, on the stack as it had run all day: the control plane stopped with SIGTERM, then for the
next few seconds, the agent failing each call in, `site.weft.localhost` answered 200 `<h1>site v1</h1>` three times
and `shop.weft.localhost` 200, `feature-login--shop.preview.weft.localhost` 401 without sign-in, and `weft deployments
list shop` exited 7, "cannot reach the control plane at http://127.0.0.1:4700: io: Connection refused". Started again
(`tools/e2e/down.sh`, then `up.sh` on the same Postgres): five projects and `shop`'s deployments were all there, both
productions answered 200 and the preview 401. `specs/features/control-plane-down.feature` holds the same promise on
every run, the control plane really stopped (its connections closed, its port refusing) and started again.

### 9. A second server

Start `weft-agent` as `srv_b` with `WEFT_MEMORY_MB=8192` and a router on :8081. A new project lands on `srv_b`
(the most free memory, with neither server at work), answers on :8081 and is 404 on :8080; `weft servers list` shows what
each server holds. While `srv_b` builds something slow, a new project lands on `srv_a`, as `weft deploy --dry-run` says.
Two new projects with slow builds, deployed at once with both servers idle, get a server each (decision 0247).

### 10. An agent over MCP

Make a token (`weft tokens create --name claude --project shop`) and drive `weft mcp` with it, as a coding agent
does: `deploy` a branch with an `idempotency_key`, the same call again (same deployment), `list_deployments`
until ready, `get_logs`; `deploy` of production, `rollback` and another project's `list_env` are refused, and
`weft activity` names the agent token.

### 11. A server over SSH

Run an `sshd` on :2222 with a `deploy` user, then, against a control plane with `WEFT_SSH_PRIVATE_ADDRESSES=1` (as
`up.sh` starts it: 127.0.0.1 is not a public address), `weft servers connect 127.0.0.1 --user deploy --port 2222`, add
the printed key, and `weft servers install <id>`: in a container without systemd it installs nothing and says
what to change (systemd, root or passwordless sudo). Until it is installed, `weft servers list` shows the server as not installed
with the command that adds its key under it, so the key can be found again (last checked 3 December 2026).

Then the supported systems (decision 0091): the same sshd started in a mount namespace (`unshare -m`) that binds
another `/etc/os-release` over the sandbox's (Ubuntu 24.04.5), a tmpfs with `system/` over `/run/systemd`, and a
stand-in `systemctl` that says a systemd version, logged into as root with the server's key, against a control plane
in memory on :4790. Ubuntu 22.04.5 with systemd 249 was refused (exit 6) with `do-release-upgrade` and "systemd is
249: Weft needs systemd 254 or later"; Debian 12 (bookworm) with 252 with "upgrade it to Debian 13 (trixie)" and the
same for 252; Ubuntu 24.04 with systemd 252 with the systemd line alone; `weft servers list` kept it not installed.
`install/self-host.sh` in the same namespaces said the same three, word for word, and exited 1 before installing
anything; on the sandbox as it is (systemd 255) it passed the check and stopped at "say which release to install"
(last run 6 December 2026).

### 12. The agent restarts

Send requests every 50 ms while you stop `weft-agent` with `TERM`, as an upgrade does, and start it again:
every request answers, and the app is the same process before and after (`pgrep -f '^node server.js'`).
Count the project's log lines, restart the agent with no traffic, and count again: the same number. On the
last run all 200 requests answered 200. The first run of this flow failed: a clean stop stopped every app (502
until the agent was back), and systemd's default `KillMode` would have killed them anyway (decision 0034).

Then freeze and wake through the restarted agent: with `counter`'s production allowed to freeze after a minute
(`$W projects update counter --freeze-production 1`), restart the agent, leave counter idle, and it freezes (its
container gone, in the agent's `frozen.json`); restart the agent again and a visit wakes it (200 in 0.39 s). Until
3 December 2026 neither happened: the restarted agent had heard no hello and refused every freeze and wake as from
a router that was gone, so the router took counter for frozen while it ran (uptime checks found it "asleep") and
answered its visitors 503 "could not be started" until the router itself restarted. The agent now answers such a
command `unheard`, and the router says hello again and asks once more (`specs/tla/FreezeWake.tla`, `HeardAgain`).

### 13. `weft link` and `weft dev`

In a checkout whose `origin` is `git@github.com:acme/shop.git`: `weft link` finds the project from the remote and
the folder's place in the repository; `weft dev` runs the dev command with the preview variables at
`http://<branch>--shop.localhost`; `weft deploy --dry-run` names the linked project.

### 14. A server that lost its builds

Deploy `shop` and `site`, push a new commit to `acme/shop` without deploying it, then `tools/e2e/down.sh`,
remove `$WEFT_E2E/data-a` and `tools/e2e/up.sh` again (Postgres keeps everything). The agent asks for the
routed revisions it has no build for, and each is built again there: both answered within a second of the
agent starting, `shop` still as deployed (rebuilt at its deployment's commit, not at the branch's new tip),
and each project still has its one deployment. The jobs table shows `rebuild:<revision>:srv_a:<folder id>`.

The first run failed: the apps answered 503 until someone deployed again, with nothing rebuilding them, and
the router's answer showed the build's path on disk to visitors (now only in the router's log).

Then a rebuild that fails: before `up.sh`, move `$WEFT_E2E/git/acme/shop.git` aside. `site` is rebuilt; `shop`
answers 503 and its rebuild job is `failed` ("does not appear to be a git repository"). Put the repository back:
`shop` still answers 503 for the rest of that ten-minute round, and is rebuilt and answering within seconds of
the next (`rebuild:<revision>:srv_a:<folder id>:<round>`, one job a round, still one deployment). Before decision
0039 it answered 503 for good: `specs/tla/Rebuild.tla` found that, and this run is the fix seen working.

### 15. Replicas

The shop's `/slow` answers after two seconds and `/whoami` answers with the replica's process id.

```sh
for i in $(seq 1 30); do r shop.weft.localhost /slow/$i -o /dev/null -w "%{http_code}\n" & done; wait
pgrep -fc '^node server.js'                # 4: 30 in flight wants four replicas of eight each
for i in $(seq 1 12); do r shop.weft.localhost /whoami; done | sort | uniq -c   # three to each replica
```

Then change the shop's answer, push it, and `$W deploy shop` while a loop sends a request every 20 ms: the new
revision starts with four replicas too, the old four leave the upstreams once the router has let go of them,
and they stop once drained. With no traffic, one replica goes each minute until one is left. On the last run:
four replicas about 1.5 seconds into the spike, all 30 answered; 1,299 requests through the deploy, all 200
(134 from v1, then 1,165 from v2); four, three, two, one over the next three minutes.

The first run found one bug, fixed with a test: sequential requests all went to the first replica, since a tie
always went to the first, so ties now take turns. A second came from reviewing the design while running it, and
is also fixed with a test: a request that had read the old routing table could find its revision just
unpublished, so the agent now waits until the router has let go of it (`must-fail-unrouted`,
`must-fail-tableonly`).

### 16. A server's own key

`weft servers connect 127.0.0.1 --user deploy --port 2222`, then `weft servers install-script <id>` twice: the
same script both times, and its `WEFT_AGENT_TOKEN` is `wsa1.team_default.<id>.<signature>`, not the operator's
agent token. Start a second agent with that key as `<id>` (with `WEFT_MEMORY_MB=8192`, so new apps land there)
and a router on :8081, then create and deploy `shop`: it is placed on `<id>`, built by that agent and served by
its router, and `srv_a` builds nothing. An agent started with the same key as `srv_a` logs "this agent's key is
<id>'s: it cannot act as srv_a" and is given nothing; one with the key's last character changed is refused
(401). Restart the control plane (same `WEFT_SECRET_KEY`): the install script is unchanged, and the next deploy
is claimed and built by the keyed agent without restarting it.

### 17. Two teams on one control plane

Nothing in the product makes a second team yet (open sign-up is next, decision 0041), so give one a member
and a personal token in Postgres: a token `wbt_<64 hex>` kept in `$E/other-token`, and rows in `members`
(`team_other`, `octocat`) and `api_tokens` (`team_other`, its `sha256:` digest). With that token, `projects
list` is empty; `projects get shop`, `deploy shop` and `env list shop` are 5 (no project called shop);
`projects create shop` is 6, "shop is taken: a project's name is its address on the platform"; `projects
create blog --repo acme/site` works, and the operator's list still shows only its own. The operator's agent
token `ci` is not in the other team's `tokens list`, and its `tokens revoke` of it changes nothing (the token
still works); `members list` shows only `octocat`, and `members remove hubot` (the operator's member) says
hubot was not a member. A signed push to `Acme/Site` deploys both `site` and the other team's `blog`; `blog`'s
build waits, because the team has no server of its own and an app is placed only on its own team's.

Then its servers. With the other token, `servers list` is empty; `servers install-script`, `servers install` of
the operator's connection and `servers label srv_a preview` are 5. `servers connect 127.0.0.1 --user deploy
--port 2222` connects one, which the operator's `servers list` does not show; its install script's key is
`wsa1.team_other.<id>.<signature>`. Start an agent with that key as `<id>` and a router on :8081: within a second
both of `blog`'s waiting builds are claimed and built there, `blog` answers on :8081 and is 404 on :8080, and
`site` is 404 on :8081. An agent started with that key as `srv_a` logs "this agent's key is <id>'s: it cannot act
as srv_a"; a deploy of `site` is still built by `srv_a` alone.

Then clouds and the activity log, after migration 0024 (every entry before it is the first team's, octocat's
`servers.connect` among them). The other team's `activity` is empty until it sets a variable on `blog`, and
then shows that alone; the operator's shows its own `env set` on `site` and not octocat's. The other team's
`clouds list` is empty and `servers create hetzner` is 5, "hetzner is not connected".

### 18. The dashboard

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

### 19. A cloud account, through a Hetzner stand-in

`tools/e2e/up.sh` starts `tools/e2e/cloud.mjs` on :4702, which answers the three calls Weft makes to Hetzner's API
(create, list by label, delete) in memory, and points the control plane at it with `WEFT_HETZNER_API_URL`; it answers
DigitalOcean's and Vultr's the same way (`WEFT_DIGITALOCEAN_API_URL`, `WEFT_VULTR_API_URL`, flow 80). The servers it
makes never boot, so they stay provisioning; everything up to that is Weft's own code.

```sh
umask 077; [ -f $E/hcloud-token ] || openssl rand -hex 16 > $E/hcloud-token
HCLOUD_TOKEN=bad-token $W clouds connect hetzner --region fsn1 --max-servers 2   # 3: the provider refused the token
HCLOUD_TOKEN=$(cat $E/hcloud-token) $W clouds connect hetzner --region fsn1 --max-servers 2
$W clouds scaling hetzner dry-run
$W servers create hetzner && $W servers create hetzner    # srv_… in hetzner fsn1 at 203.0.113.1, then .2
$W servers create hetzner                                 # 6: at its limit of 2
$W clouds disconnect hetzner                              # 6: destroy them first
$W servers destroy <id>                                   # each; once more: 5, no such server
$W clouds disconnect hetzner                              # its token is forgotten
```

The refused token said "the provider refused the token: unable to authenticate" (Hetzner's words, passed on);
`servers list` showed each new server as provisioning at `hetzner fsn1`; `clouds list` named both under hetzner
with scaling `dry-run`; the activity log listed connect, scaling and both creates as the operator's. Last run 3
December 2026.

### 20. Importing from Vercel, through a Vercel stand-in

`tools/e2e/up.sh` starts `tools/e2e/vercel.mjs` on :4703, which answers the three calls an import makes to
Vercel's API (the project, its variables decrypted, its domains) and points the control plane at it with
`WEFT_VERCEL_API_URL`. Every token but one starting `bad-` sees three projects: `storefront`, linked to `acme/shop`,
`long-names`, whose one variable has a name wider than a phone, and `loose`, linked to nothing.

```sh
umask 077; [ -f $E/vercel-token ] || openssl rand -hex 16 > $E/vercel-token
VERCEL_TOKEN=bad-token $W import vercel storefront                 # 4: Vercel did not accept the token
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel nothing-here  # 5: no project called nothing-here
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel loose         # 3: not linked to a GitHub repository
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel storefront
$W env list storefront && $W domains list storefront && $W deploy storefront
r storefront.weft.localhost /cart && r www.storefront.example /cart
```

The import made `storefront` from `acme/shop` with `GREETING` for production and previews and the domain
`www.storefront.example`; said "Carried the build settings made on Vercel's dashboard: build command `npm run build
--if-present`." (decision 0098), which `weft projects get storefront` then showed as its build command; and named the
four things it left behind, each with what to do instead: `API_SECRET` (sensitive: `weft env set storefront
API_SECRET`), `DEBUG` (development only), `storefront.vercel.app` and the branch domain `staging.storefront.example`.
A second import said "into the project it already had". Deployed, its build log showed `$ npm run build --if-present`
after `$ npm install`, both addresses answered `shop v1 greeting=from-vercel path=/cart`, and the activity log listed
both imports and the deploy. Last run 6 December 2026 (the stack started with `WEFT_E2E_MEMORY_MB=4096`, its server
full of earlier flows' productions at the default 2048).

The switch from Vercel (decision 0098), on the same stack restarted on this tree's binaries, whose control plane checks
custom domains against the DNS stand-in (records made at :4708, as in flow 85):

```sh
dns() { curl -s --noproxy '*' -XPOST http://127.0.0.1:4708/_stand-in/records -d "$1"; }
$W domains remove storefront www.storefront.example         # so a new project can take it
dns '{"name":"www.storefront.example","cname":"cname.vercel-dns.com"}'
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel storefront --name shop6
$W deploy shop6 && ready shop6                               # step 1
dns '{"name":"www.storefront.example","cname":"shop6.weft.localhost"}' && $W domains list shop6   # step 2, 20 s later
r www.storefront.example /
```

The import ended with "The switch from Vercel:", "1. Deploy production first, so it answers once DNS points here:
weft deploy shop6", "2. www.storefront.example points at Vercel (cname.vercel-dns.com): make it CNAME www
shop6.weft.localhost at the DNS provider for storefront.example.", then "Weft takes each domain's certificate as soon
as its record resolves. `weft domains list shop6` says when each is live.", and no "Deploy it with" line. Following
both steps, `weft domains list shop6` read `http`, "Live over HTTP: it points at production, and no public authority
issues certificates for its name." (a `.example` name), and the router answered `shop v1 greeting=from-vercel path=/`
for `www.storefront.example`. The same import with `--json` (into `shop7`, the domain taken back again) carried
`switch`: the domain with its record (`CNAME www shop7.weft.localhost` in zone `storefront.example`), `status`
`elsewhere` and `status_detail` `Vercel (cname.vercel-dns.com)`, and `production` null. On the dashboard's Projects page,
signed in as octocat, importing into `shop8` listed "The switch from Vercel" as the same two numbered steps, the
record and the command as code, with the certificate line under them and "Open shop8." after; at 390 px (into `shop9`)
nothing scrolled sideways. `www.storefront.example` went back to `storefront` afterwards. Last run 6 December 2026.

### 21. Open sign-up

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
390 px. Last run 3 December 2026.

### 22. Held claims, timed

On a stack started with `WEFT_E2E_PROFILE=release`, after flows 1 and 2 have made `site` and `shop`, and with `W`
exported:

```sh
tools/bench/turnaround.py deploy site site.weft.localhost "site v1"        # served at about 0.1 s (was 4.9 s)
tools/bench/turnaround.py deploy shop shop.weft.localhost hello /cart      # about 0.5 s, most of it Node starting
# Commit "site v2" to $WEFT_E2E/work/site, push it to $WEFT_E2E/git/acme/site.git, deploy it, then with V1 the oldest:
tools/bench/turnaround.py switch site.weft.localhost "site v1" -- promote site $V1   # about 0.02 s (was 5.0 s)
tools/bench/turnaround.py switch site.weft.localhost "site v2" -- rollback site      # about 0.02 s (was 1.05 s)
tools/bench/turnaround.py logs shop shop.weft.localhost /cart              # under a second (was up to 5 s)
```

Then start a second control plane on :4710 with the same environment as the first (`WEFT_LISTEN=127.0.0.1:4710`)
and run the switches with `WEFT_API_URL=http://127.0.0.1:4710`: the agent, holding its claim on :4700, hears
through Postgres as fast. Cut every connection (`select pg_terminate_backend(pid) from pg_stat_activity where pid
<> pg_backend_pid()`) and run them again: both control planes `LISTEN` again within a second and nothing is
slower. A deploy made after a rollback goes "Ready" and is not served until promoted (decision 0040).
`node tools/bench/http.mjs` times the API and the router themselves: on the same stack `GET /v1/projects` was p50
0.5 ms (8,600 a second at 32 at once) and a static page through the router p50 0.2 ms (12,000 a second). An idle
agent used 0.2% of a CPU. A page of the site over 1 KB (commit a long `public/index.html` and deploy it) comes back from
`r site.weft.localhost / -H "Accept-Encoding: gzip" -D -` with `content-encoding: gzip`, `vary: Accept-Encoding`,
an `etag` and `cache-control: public, max-age=0, must-revalidate`; the same request with `If-None-Match` set to that
tag is a `304` of no body (decision 0044): 5,057 bytes went as 122, and the gzipped path ran as fast as the plain one.
`node web/dashboard/scripts/visit-timing.mjs` (add `slow` for 1.6 Mbps and 150 ms) times
the dashboard's first visit and two after it: 157 KB, 336 ms to the load event (1.2 s on the slow link), then about
1 KB each, a `304`; with the build's compressed copies removed it was 573 KB and 714 ms (3.3 s).
`node web/dashboard/scripts/flow-timing.mjs` (same `slow`) signs in through the GitHub stand-in and times what a
member waits for, each step to its data on screen: the projects page 200–210 ms, a project opened from the list
120–140 ms (320–520 ms before pages were opened without loading the page again), its variables tab 95–100 ms (580–630),
back to the projects 48 ms (240); on the slow link 390, 230, 180–210 and 48 ms. Last run 3 December 2026.
With `WEFT_E2E_DATABASE_DELAY_MS=70 tools/e2e/up.sh` the control plane's database is 70 ms a trip away, as
production's is, and the same script shows what its visitors wait for: the projects page 1.1–1.2 s, a project 2.3–2.4 s,
the servers page 2.4–2.5 s, opened, reloaded or in a new tab (180–250 ms with the database beside it).
`node web/dashboard/scripts/api-timing.mjs` times each call those pages make: `/v1/servers` 2.4–2.6 s, `/v1/me` 290 ms,
`/healthz` 1–3 ms. Last run 24 December 2026, on release builds.

### 23. A private repository, through Weft's GitHub App

On a fresh stack (`tools/e2e/down.sh --wipe`, `repos.sh`, `up.sh`), whose GitHub stand-in plays the App
(`tools/e2e/github-app.mjs`, with a key `up.sh` made) and serves `$WEFT_E2E/git` over HTTP as GitHub does, which
is where srv_a clones from. `$W members add octocat`; `$W github repos` says the App reads none of the team's
repositories yet, with the stand-in's install address. `git clone http://127.0.0.1:4701/acme/shop.git` works:
nothing has made it private yet.

In a browser (or `curl` with a cookie jar, following each redirect), open
`http://127.0.0.1:4701/apps/weft-e2e/installations/create?account=acme&repositories=shop` and sign in at the
stand-in as `octocat`, an admin of acme there: the install page sends the browser to the Setup URL, which sends it
through sign-in with `installation=1`, and it lands on the dashboard. `$W github repos` lists `acme/shop  private`;
an anonymous clone now answers "repository not found", and `select * from github_installations` has `1|acme|
organization|team_default`. `monalisa`, a member but no admin of acme, doing the same lands on "The App was not
connected": "Only an admin of acme can connect its installation of the App", with a link on to Weft.

`$W projects create shop --repo acme/shop`, `site` from `acme/site`, deploy both: both go "Ready" and `r
shop.weft.localhost /` answers "shop v1". The stand-in serves a private repository only with a token the App was
given for it, so shop's clone carried one; `grep -r ghs_` over `$WEFT_E2E` (the agent's builds, every log)
finds nothing. Commit v2 to shop and deliver a signed push naming `installation: 99`, which no team linked:
`{"deployments":[]}`; the same push from installation 1 deploys, and shop answers "shop v2". An `installation`
event `deleted` answers `{"unlinked":true}`, `$W github repos` says it reads none again, and a deploy of shop
fails with "acme/shop at main was not found: check the branch, and that Weft's GitHub App reads it if it is
private (`weft github repos`)". With the dashboard built, install it again on acme for `shop site billing`, sign in
at `http://127.0.0.1:4700/` as octocat and open New project: the repository field offers `acme/billing`, `acme/shop`
and `acme/site` (each "private") as you type, and the line under it reads "The repositories Weft's GitHub App reads
are offered as you type. Install it on more", linking to the stand-in's install page; nothing scrolls sideways at
390 px. The first run's refusal page led nowhere and the failure only said "this server may
not read it"; both now say what to do. Last run 3 December 2026.

As it starts, the control plane asks which events the App is subscribed to, and `grep "GitHub App is" $WEFT_E2E/cp.log`
has "the GitHub App is sent every event Weft acts on: push, pull_request". After `WEFT_E2E_APP_EVENTS=push up.sh` it has
"the GitHub App is not sent pull_request, which Weft acts on: turn it on under 'Permissions & events' in the App's
settings on GitHub". `up.sh` does not wait for the GitHub stand-in, so about every other start the line is the one below,
with "Connection refused": run `up.sh` again. With another key in `WEFT_GITHUB_APP_KEY`, or nothing listening at
`WEFT_GITHUB_API_URL`, it has "could not check which events the GitHub App is sent, and tries again in a day: ..." with the
reason, and `/healthz` answers 200; without the App's settings, no line. `curl http://127.0.0.1:4701/app`, not signed by
the App, answers 401. Last run 23 December 2026.

### 24. Your own bucket, against moto

moto stands in for S3, from a virtualenv of its own:
`python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'`
once, then `~/.cache/weft-moto/bin/moto_server -p 5056`. It checks no signature on a URL-signed request, which is why the
adapter's signatures were checked against botocore's instead (decision 0046). Make a bucket `hand-weft` in it with that
virtualenv's boto3 (`~/.cache/weft-moto/bin/python3`), then start a control plane with
`WEFT_STORAGE_PRIVATE_ENDPOINTS=1` (moto is on 127.0.0.1) and point `weft` at it.

`$W storage show` says no bucket is connected and that servers keep builds on their own disk. `AWS_SECRET_ACCESS_KEY=x
$W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket hand-weft --access-key-id x` says
"Connected hand-weft/weft/: writing, reading and deleting all worked" with the endpoint, region and key id, and a
listing of the bucket finds nothing: the probe was deleted. `$W storage show --json` has the place and
`access_key_id`, and no secret. `--bucket not-there` exits 3 with "404 NoSuchBucket: The specified bucket does not
exist"; `--endpoint s3.amazonaws.com` exits 3 with "is not an S3 endpoint" and an example; with
`AWS_SECRET_ACCESS_KEY` unset and nothing piped it exits 3 with "no secret access key: set AWS_SECRET_ACCESS_KEY, or
pipe it in (never on the command line)"; `echo x | $W storage connect ... --prefix apps/weft` connects
`hand-weft/apps/weft/`. `$W storage disconnect` says what is in the bucket stays there; again, it exits 5, "no
bucket is connected". Restarted without the switch, `--endpoint http://127.0.0.1:5056` and
`--endpoint http://169.254.169.254` both exit 3: "the endpoint is not at a public address". The sandbox's shell
has an `AWS_SECRET_ACCESS_KEY` of its own, so "no secret" has to be run with `env -u`.

`$W storage policy --bucket hand-weft` prints the IAM policy (put, get and delete on `hand-weft/weft/*`, listing only
under `weft/`) and what to make on R2, Spaces and B2; `--prefix ""` drops the listing's condition; a bucket name with a
quote in it exits 3. On the dashboard (the control plane serving `web/dashboard/out`, signed in through the GitHub
stand-in), the Servers page's Storage section says builds stay on each server; "Connect a bucket" opens the form, and
"The policy the key needs" shows the policy for the bucket and prefix as typed (`arn:aws:s3:::e2e-weft/dash/*`).
Connecting moto's bucket under `dash` says "Connected e2e-weft/dash/: writing, reading and deleting all worked", the
heading now says servers keep their builds there, the bucket's card shows the endpoint, region and key id and no
secret, and nothing is left under `dash/`. Disconnecting, after typing `e2e-weft`, puts the heading back. Looked at
on a desktop and a phone. Last run 3 December 2026.

### 25. Builds kept in the team's bucket

On a fresh stack started with the bucket switch (`tools/e2e/down.sh --wipe`, `repos.sh`,
`WEFT_STORAGE_PRIVATE_ENDPOINTS=1 up.sh`) and a bucket `e2e-weft` made in moto (flow 24): `AWS_SECRET_ACCESS_KEY=x
$W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket e2e-weft --access-key-id x`, then
`$W projects create shop --repo acme/shop`, `echo hello | $W env set shop GREETING`, `$W deploy shop`. It goes ready
and `r shop.weft.localhost /` answers `shop v1 greeting=hello path=/`; within a second the bucket holds
`weft/images/<project>/<revision>.tar.gz`, and `$W logs shop` has a `build` line: "kept this build in the team's
bucket, for any server that lacks it". The archive (`tar tzvf`) is `weft.json`, with the commit and the deploy spec,
and the checkout under `build/`: no `.git`, and `hello` appears nowhere in it.

Stop srv_a's agent and router, move `$E/git/acme/shop.git` away (a clone now answers "not found"), and start both
again on an empty `$E/data-a`, the agent with `WEFT_AGENT_TOKEN=$(cat $E/agent-token)` and the rest as `up.sh` has
it. Within seconds `r shop.weft.localhost /` answers `shop v1 greeting=hello path=/` again, `$W deployments list
shop` still shows the one deployment in production, and `$W logs shop` adds "took the build from the team's bucket:
nothing was cloned or built". Move the repository back afterwards. The first restart left out the agent's token,
which `up.sh` exports itself: the agent said so and stopped. Last run 3 December 2026.

### 26. Apps in containers

On the stack as `up.sh` starts it (root, runc installed), after flow 2: `runc --root $E/data-a/containers/state list`
shows one container per web process, named `<project>.<revision>.web`. Its limits are in the cgroup
(`/sys/fs/cgroup/memory/weft/<id>/memory.limit_in_bytes`, `pids/weft/<id>/pids.max`, `cpu/weft/<id>/cpu.cfs_quota_us`
on cgroup v1): 536870912, 1024 and 100000 for production. Inside (`runc ... exec <id> sh -c '...'`): `id` is
`nobody`, `find $E -maxdepth 4` shows only the path to its own build, `$E/agent-token` is not there, `touch /usr/x`
is refused as a read-only file system, every capability set is zero, and `node` is `/opt/node22/bin/node` (Node
here is installed outside `/usr`).

Push a branch `feature/login` to `$E/git/acme/shop.git` and `$W deploy shop --branch feature/login`: its container
is held to 268435456, 256 and 50000. `$W promote shop <its id>`: within a second the same container (the same pid in
`runc list`) is held to production's 536870912, 1024 and 100000, and `r shop.weft.localhost /cart` answers from it.
Flows 2, 4 (rollback and promote) and 12 then run as written, with `runc list`'s pids in place of `pgrep`'s.

The first run failed twice. The agent made its data folder under the session's `umask 077`, so a container's root
folder could not be read by the app's user ("exec: sh: executable file not found"): runc and the root folder are now
made readable whatever the agent's umask, and `up.sh` starts the agent under 022, as systemd does. Then Node,
installed in `/opt/node22` here, was not in the container ("npm: not found"): the folder a runtime the agent's
`PATH` finds is installed in is now shown read-only. Last run 3 December 2026.

### 27. A build output with middleware

`$W projects create edge --repo acme/edge && $W deploy edge && ready edge`. Its build (in `repos.sh`) writes what
Next.js's adapter leaves: two prerendered pages (`/about` through an `overrides` entry), a Node function for
everything else, an edge function at `/api/edge`, and middleware on `/account`, `/old`, `/beta` and `/api`. The
deploy names both edge functions as run by Node. Through the router, `H=edge.weft.localhost`:

- `r $H /` is the prerendered home page (no middleware route matches it), and `r $H /about` the about page.
- `r $H /old -i`: 307 to `http://edge.weft.localhost/about`, the middleware's own redirect.
- `r $H /account -i`: 401 "sign in first". With `-H "Cookie: member=ada"`: 200 "rendered /account for ada", the
  name the middleware put in a request header, with its `set-cookie: seen=1` and `x-served-by: middleware` on
  the answer. `/account/x?y=1` keeps its query.
- `r $H /beta`: the about page, by the middleware's rewrite.
- `r $H /api/edge -H "Cookie: member=ada"`: "edge /api/edge member=ada". With `-H "x-member: admin" -H
  "x-weft-function: render"` instead: "edge /api/edge member=nobody": the router took the forged function name
  off, and the middleware's header replaced the forged one.

Then the branch `next-matcher`, whose middleware route is the matcher Next.js writes, with a negative
look-ahead (`(?!_next\/static|_next\/image|favicon.ico)`): `$W deploy edge --branch next-matcher`, `ready edge`,
and `$W promote edge <its id>`. The deploy names only the two edge functions (decision 0049). `/` and
`/_next/data/b1/account.json` carry `x-served-by: middleware`; `/_next/static/chunk.js` and `/favicon.ico` reach
the Node function without it, as "for a visitor"; `/account` is still 401 and `/old` still 307.

And a single-page app: a branch `spa` of `acme/site` whose `vercel.json` is `{ "outputDirectory": "public",
"rewrites": [{ "source": "/((?!api/).*)", "destination": "/index.html" }] }`, deployed as a project `spa` and
promoted. `/pricing`, `/deep/link` and `/apis` answer the page; `/api/users` is 404; `/photo.png` is the image.
A request sent the instant `weft promote` returned was a 404, and the next one the page: the router had not yet
heard of the new production host (flow 22 times that at 0.02 s).

The first run's `/about` reached the Node function: the build wrote `about.html` with no `overrides` entry, which
the Build Output API serves only at `/about.html`. The repository now has one, as Next.js writes.

Again on 9 December 2026, with the agent and router rebuilt after the fuzzer found patterns fancy-regex reads from
Oniguruma and PCRE (decision 0117): a folder holding only `.vercel/output` (`static/index.html`, and a `config.json`
whose first route's source is the fuzzer's, calling itself with `(?P>0)`, and whose second has a header condition
`(a)?(?(1)b|c)`), deployed with `weft deploy rxo225 --folder .`. The deploy went ready with two warnings, "left out,
as the router cannot read the pattern `^/P~~...` (it uses a subroutine call, which JavaScript's regular expressions
do not have)" and the same for the condition ("it uses a conditional"); `/`, `/h` with `x-a: ab`, `/Psourcespi` and
`/anything` answered the page in 7 to 9 ms each. A `vercel.json` rewrite whose source holds the other finding,
`/((?(5)LQp!T)*/x)`, was refused by the router ("this build cannot be served" with `reason="... it uses a conditional,
which JavaScript's regular expressions do not have"`), where before it compiled and the engine panicked as it matched; but
that deploy had gone ready and to production, and every request to it answered 503, the reason only in the router's
log. With the agent rebuilt again (a route the router could not compile now stops the deploy): `rx225` deployed a
good folder (`/go` rewritten to the about page) to production, then the folder with the conditional. That build
failed in seconds, and `weft deployments list rx225` showed it `failed` with "vercel.json: `/((?(5)LQp!T)*/x)`: it
uses a conditional, which JavaScript's regular expressions do not have", production still the good revision, and
`/` and `/go` still its pages. Last run 9 December 2026.

### 28. Where a server is reached

The agent says where it is reached as it calls in (decision 0050): `WEFT_PUBLIC_ADDRESS` when given, or else
the address its own machine reaches the control plane from. `$W servers list` shows an `ADDRESS` column once
any server has one: srv_a's `127.0.0.1`. A second agent, srv_b, started as `up.sh` starts srv_a but with
`WEFT_PUBLIC_ADDRESS=2001:db8::b`, is listed with `2001:db8::b`; `$W servers list --json` carries both as
`address`, and `psql -c "select id, address from servers"` has them as the API does. Given
`WEFT_PUBLIC_ADDRESS=server.example.com`, the agent stops before calling in: "WEFT_PUBLIC_ADDRESS is an IPv4 or
IPv6 address, not `server.example.com`". The migration that adds the column ran on the stack's existing Postgres.
srv_b, stopped, goes offline and is never chosen for an app (placement takes online servers only). Last run
3 December 2026.

### 29. App names in DNS

`up.sh` starts the control plane with `WEFT_DNS_LISTEN=127.0.0.1:5353 WEFT_DNS_PRIVATE_ADDRESSES=1` (everything
here is at 127.0.0.1, a private address). Its log says `app names are answered here over UDP and TCP
domains=weft.localhost, preview.weft.localhost address=127.0.0.1:5353 name_servers=127.0.0.1 private_addresses=true`,
then a line for each name its first pass published: `a name is published domain=shop.weft.localhost addresses=127.0.0.1`
and every preview.
`node tools/e2e/resolve.mjs NAME` asks it as a resolver does (Node's own, c-ares): `shop.weft.localhost`, in any
letter case, and `main--shop.preview.weft.localhost` answer `127.0.0.1`; `spa.weft.localhost` (spa has nothing in
production), `nothing.weft.localhost` and `a.shop.weft.localhost` answer `ENOTFOUND`; `example.com` `EREFUSED`;
`weft.localhost NS` names the name server, `preview.weft.localhost SOA` gives its SOA (hostmaster at the domain,
60 s for a name that is not there), and `weft.localhost` itself `ENODATA`. A branch pushed to acme/shop and
deployed (`$W deploy shop --branch dns-check`) resolved 42 ms after `$W deployments list shop` showed it ready: the
loop is woken by the build's report, not its 30-second timer. The control plane will not start with
`WEFT_DNS_NAMESERVERS=ns1.weft.localhost` (a name inside its own domain), `WEFT_DNS_LISTEN=5399` (no address) or
a port already taken, and says which. Last run 3 December 2026.

Through Cloudflare: `WEFT_E2E_DNS=cloudflare tools/e2e/up.sh` starts a stand-in for Cloudflare's API
(`tools/e2e/cloudflare.mjs`, with the zone `weft.localhost` and an owner's `www` record in it) and gives the
control plane `WEFT_CLOUDFLARE_TOKEN` in place of `WEFT_DNS_LISTEN`; its log says "app names are
published in their domains' zones" with `provider="Cloudflare"`. `curl :4704/__records` then lists every
app's production and preview name as an A record at 127.0.0.1, TTL 60, not proxied, with Weft's comment, and the
owner's `www` record as it was. A branch deployed (`$W deploy shop --branch cf-check`) had its record 972 ms after
it was ready (passes that call an API are two seconds apart at least); a record with Weft's comment planted at
`gone.weft.localhost` was removed by the next 30-second pass (`a name is removed domain=gone.weft.localhost`). A control
plane with a token the stand-in refuses logs "Cloudflare refused the token: Authentication error (10000). It needs
Zone → DNS → Edit on the zones that hold Weft's domains"; one whose platform domain no zone holds says "Cloudflare
has no zone holding apps.example.net that this token can see"; neither log holds the token. It will not start
with both `WEFT_DNS_LISTEN` and `WEFT_CLOUDFLARE_TOKEN`, or with `WEFT_CLOUDFLARE_API_URL=api.cloudflare.com`.
Last run 3 December 2026.

Through Route 53: `WEFT_E2E_DNS=route53 tools/e2e/up.sh` starts moto's Route 53 (`tools/e2e/route53.sh`, with a
public hosted zone for `weft.localhost` and an owner's `www` A record in it) and gives the control plane a key in
`WEFT_ROUTE53_ACCESS_KEY_ID` and `WEFT_ROUTE53_SECRET_ACCESS_KEY`; its log says "app names are published
in their domains' zones" with `provider="Route 53"`. `tools/e2e/route53.sh records` then lists
every app's name as an A record at 127.0.0.1, TTL 60, each with a TXT record holding Weft's mark beside it, and the
owner's `www` as it was. A branch deployed (`$W deploy shop --branch r53-check`) had its record 2.0 s after it was
ready (passes are five seconds apart at least); an A record and Weft's mark planted at `gone.weft.localhost` were
removed 12 s later. With an A record of the owner's at `owned--shop.preview.weft.localhost`, a branch deployed as
`owned` was ready and its name left to the owner: the log said once "a name is not published
domain=owned--shop.preview.weft.localhost error=the DNS provider refused: owned--shop.preview.weft.localhost has
records of its owner's in Route 53
(A): Weft leaves them as they are", and the other names were kept as before. With Route 53 unreachable the log
says "names in DNS were not brought up to date error=DNS is unavailable right now: Route 53: io: Connection refused",
and neither it nor any other line
holds the secret key or session token. It will not start with Route 53's key and `WEFT_CLOUDFLARE_TOKEN` ("are both
set ... so keep one"), with a key id and no secret ("go together"), or with `WEFT_ROUTE53_API_URL` holding a path.
moto takes any key, so a refused one is held by `weft-adapter-route53`'s tests, not here. Last run 3 December 2026.

### 30. When each project's apps freeze

`$W projects get shop` says "freeze  previews after 15 idle minutes (default); production stays on (default)".
`$W projects update shop --freeze-previews 1 --freeze-production 2` says "previews after 1 idle minute; production
after 2 idle minutes", and the router's `routes.json` gives shop's preview names 60 and its production 120 within a
second. shop's production never froze: its `vercel.json` has a cron each minute, and a cron's request keeps it
busy, as it should. edge (a web process, no cron) with `--freeze-production 1` did not freeze either, the first
time: its production build also answers at its branch's preview name, which carried the preview default of 900 s,
and the router freezes an app only after the longest limit of its hosts. Fixed (decision 0051): every host of
production's build carries production's limit. Run again, edge's production was in `frozen.json` 75 s later, and
`r edge.weft.localhost /` woke it and was answered 200 in 0.17 s. `--freeze-previews never` gives every preview
of shop no limit; `--freeze-production default` gives production none. Through `weft mcp`, `update_project` with
`freeze_previews: "5"` answered the project with `"previews_after_minutes": 5`, and `freeze_production:
"forever"` was an error saying "`forever` is not a number of idle minutes from 1 to 10080, `never` or `default`".
`projects update` says when what it changed applies: "Updated edge: from now" for a freeze, "from its next deploy"
for a root directory.

In the dashboard (a member added with `$W members add monalisa`, removed afterwards), edge's Settings tab has a
"Freezes" line saying "Previews freeze after 15 idle minutes; production after 45 idle minutes." (set from the CLI
just before). Change opens a choice for previews (Weft's default: after 15 idle minutes, Always on, Freeze after…)
and for production (Always on, Freeze after…), each with its minutes when chosen. Previews at 5, saved: "Saved: from
now, previews freeze after 5 idle minutes; production after 45 idle minutes.", and the line says the same at once.
The router's table follows a change in 0.21 s: edge's production build at 2700 s under both its names (its own and
`next-matcher--edge`, the branch it was built from) and the `main` preview at 300 s. Nothing scrolls sideways at
390 px. edge was put back to `default` for both afterwards.
Last run 3 December 2026.

### 31. A frozen app's snapshot

`acme/counter` (`tools/e2e/repos.sh`) is a Node server that answers how many requests it has answered, counted in
memory. `$W projects create counter --repo acme/counter && $W projects update counter --freeze-production 1 && $W
deploy counter && ready counter`, then `r counter.weft.localhost /` twice: `1`, `2`.

As `up.sh` runs it, the agent says "frozen apps are stopped, and started afresh when woken" with
`error="the agent lacks CAP_SYS_RESOURCE, which CRIU needs"` (this sandbox's root cannot have it). A minute idle, the counter is in
`$E/data-a/frozen.json`, `runc list` has no container for it, and `$E/data-a/snapshots` was never made. The next
request woke it in 0.69 s, answering `1`: started afresh.

The snapshot path needs a scratch agent whose apps run as root inside their containers and whose probe ignores
`CAP_SYS_RESOURCE` (`docs/solutions/criu-and-runc.md`, never committed). With it, the agent says "frozen apps are
snapshotted with CRIU, and woken where they were". The first freeze could not snapshot the counter, and said so in
its logs (`$W logs counter`, under `freeze`): "could not take a snapshot of … so it will start afresh: …
(anon_inode:[io_uring])". Node's libuv opens an io_uring whatever `UV_USE_IO_URING` says, and CRIU cannot
save one: containers now refuse io_uring (seccomp), and libuv goes on without it. Run again, a minute idle froze it
with a 34 MB image in `snapshots/<process>/` (`drwx------`, root's) and `<process>.json` holding its port, and no
container running; `r counter.weft.localhost /` woke it in 0.14 s (0.18 s the second time) answering `3`, then
`4`: the same process, where it was. `snapshots/` was empty afterwards and `frozen.json` clear.

Frozen again, then the whole stack stopped and started (`down.sh`, `up.sh`) once the record was written: the next
agent woke it from the snapshot the last one took, `3` after `2`, in 0.12 s. Stopped instead the moment
`frozen.json` named it, before the checkpoint had finished: an image was left with no record, the wake started it
afresh (`1`), and the next reconcile removed the image, as `specs/tla/Snapshots.tla` has it.

The adapter's snapshot tests run on CI's runner with real CRIU, apps as `nobody`; there they found what this
sandbox could not show (its mounts are private and its kernel has no configfs): a container's mounts are private,
and `/sys` is shown without what the server mounts under it. Last run 3 December 2026.

### 32. A build's output

On a branch of `acme/counter`, a build that prints, slowly, then fails, with a preview variable it prints:

```sh
$W projects create counter --repo acme/counter
cd $E/work/counter && git checkout -b noisy && cat > vercel.json <<'J'
{ "buildCommand": "echo 'npm warn deprecated left-pad@1.3.0'; for n in $(seq 1 40); do echo compiling page $n; sleep 0.1; done; echo connecting to $SECRET_URL; echo 'Error: the build ran out of pages' >&2; exit 1" }
J
git add -A && git commit -qm noisy && git push -q $E/git/acme/counter.git noisy && cd -
printf 'postgres://admin:hunter2@db/counter' | $W env set counter SECRET_URL --environment preview
$W logs counter --follow > follow.txt &      # while it builds
$W deploy counter --branch noisy && ready counter
ID=$($W deployments list counter --json | python3 -c "import sys,json; print(json.load(sys.stdin)[0]['id'])")
$W deployments logs counter $ID              # 49 lines: "$ npm install" and its output, "$ echo 'npm warn ...", every page,
                                             # "connecting to [redacted]", "Error: the build ran out of pages"
$W deployments logs counter $ID --lines 2    # the last two
$W deployments logs counter $ID --after <seq> --json   # what came after a line, and `next`
$W deployments logs counter rev_nothere      # "error: no deployment rev_nothere in this project", exit 5
```

Counted each second while it built, `follow.txt` had 11, 21, 31, 41, then 49 `build` lines: the stream follows a
build as it runs. `weft mcp`'s `tools/call` of `get_build_log` with `lines: 3` answered the last three, redacted;
its schema takes `name` and `id`, and `after` and `lines`. A second deploy of the branch left the first build's
log readable by its id. `hunter2` was in neither log, but it was in the failed deployment's `error` in
`$W deployments list counter --json`: the end of a failed build's output went to the control plane unredacted, as
did an app's that stopped before it listened. The agent now redacts why a job failed, and its own notes, as it
redacts their lines. Run again with that fix, with a branch `stops` whose Procfile is
`web: echo connecting to $SECRET_URL; exit 1`: both deployments failed, `noisy`'s error ending "connecting to
[redacted]", "Error: the build ran out of pages", and `stops`'s "the web process exited before listening on its
PORT:", "connecting to [redacted]"; `hunter2` was in neither. In the dashboard (signed in as `octocat`, a member),
"Build output" on `noisy`'s row read the same 49 lines, the newest in view and the start a scroll away, at 1280 and
390 px wide, the longest wrapping and nothing scrolling sideways.

### 33. What each app did, by the minute

With `counter`'s `main` in production (in a container, the agent root) and nothing else asked of it:

```sh
for i in $(seq 1 12); do r counter.weft.localhost / -o /dev/null; done; r counter.weft.localhost /missing -o /dev/null
r main--counter.preview.weft.localhost / -o /dev/null     # 401: no sign-in
r nobody.weft.localhost / -o /dev/null                    # 404: no app here
python3 -c "import json; print(json.load(open('$E/data-a/load.json'))['minutes'])"   # the router's minutes
sleep 25                                                  # the agent's next turn
$W metrics counter --minutes 5
$W metrics counter --minutes 5 --json
$W metrics counter --deployment rev_<main> ; $W metrics counter --deployment rev_<a failed one>
```

The router's `load.json` held one minute for counter's revision within a second, and none for `nobody`. After the
agent's turn, `weft metrics counter` said "counter, the last 5 minutes: 18 requests (16 2xx, 0 3xx, 2 4xx, 0 5xx),
395 B sent", then a row a minute: 13 requests at p50 655 µs and p95 1.5 ms, 9.0 ms of CPU and 36 MB (the
container's cgroup, its page cache included); the preview's two refusals counted as 4xx; a minute with no
requests still showed the app's CPU and memory. `--json` gave the same minutes with `cpu_ms` and `memory_mb`;
`--deployment` narrowed to one deployment, and a failed one said "Nothing counted for counter in the last 3
minutes". `weft mcp`'s `tools/call` of `get_metrics` answered the same minutes.

With the dashboard built, four minutes of traffic (2 to 9 requests a second to `counter.weft.localhost`, and now and
then one to its preview, refused 401), then `counter`'s Metrics tab signed in as octocat: 731 requests, 41 KB sent,
server errors "none" (28 4xx, the preview's refusals), the slowest minute's p95 42 ms (an earlier run's), 39 MB and
587 ms of CPU from the container's cgroup; the chart's bars matched `weft metrics counter` minute by minute
(pointing at 20:08 said "196 requests, 9 4xx · p95 1.1 ms", as the CLI did), the table listed every minute with
its CPU and memory, and 6 and 24 hours drew 72 and 96 bars. Looked at at desktop and phone widths, light and dark;
at 24 hours a phone's bars were a pixel wide until the gaps between them narrowed there. Last run 3 December 2026.

### 34. Whether production is up

`up.sh` sets `WEFT_UPTIME_VIA=http://127.0.0.1:8080`: every check goes to the router with production's name as its
host, since `*.weft.localhost` resolves to nothing a check could reach. With `counter`'s `main` in production, in a
container, the agent root:

```sh
$W uptime counter            # before the first check: "has not been checked yet: Weft checks ... once a minute"
sleep 60; $W uptime counter  # "up, since 21:14 UTC"; "21:14  up  200, 2 ms"
pkill -x weft-agent    # nothing restarts the app now (the agent leaves once its held claim ends)
runc --root $E/data-a/containers/state kill <counter's container> KILL
r counter.weft.localhost / -o /dev/null -w '%{http_code}\n'      # 502
sleep 60; $W uptime counter  # one failed check: still up, "21:15  DOWN  502, 0 ms"
sleep 60; $W uptime counter; $W activity
# the agent started again as up.sh starts it: it starts counter's container afresh
sleep 60; $W uptime counter; $W activity; $W uptime counter --json
```

After one failed check counter was still up; after the second, "counter's production is down, since 21:15 UTC",
its outage "still down (502)", 1 of 3 checks answered, and the activity log had one line by `weft`: "counter's
production is down: 502 from https://counter.weft.localhost/", saying why as "2 checks in a row found no answer
under 500" (reworded since: "got no answer or a server error").
Started again, the agent ran counter in a new container within seconds; the 21:17 check found it up, the outage
read "21:15 UTC: down 2 minutes (502)", and the activity log had one line more, "counter's production is back up
after 2 minutes (https://counter.weft.localhost/ answered 200 in 1 ms)", and no other. `--json` gave the same view,
and `weft mcp`'s `tools/call` of `get_uptime` (its schema takes `name`) answered it too. The control plane's log
said `a production went down or came back name=counter change=Down {...}` and `change=Up {...}` with
`down_for: 120.001s`, once each.

Signed in as octocat, counter's page said "Down since 21:15" in red beside production's address, and pointing at
it "Production is down: checks find 502. 1 of 3 checks in the last 24 hours found it up."; once back, "Up". Looked
at at 1280 and 390 px wide, light and dark: the badge stays beside the address, which wraps under the repository
on a phone when it must, and nothing scrolls sideways.

With `$W projects update counter --freeze-production 1`, counter froze a minute after its last visit, and a check
sent by hand (`curl -A Weft-Uptime/1 -H 'Host: counter.weft.localhost' 127.0.0.1:8080/`) got the router's own `200`
with `x-weft-frozen: 1`; the checks each minute found it up and left it asleep. The first try of this found the
restarted agent refusing the freeze (flow 12), fixed since.

Three things were fixed on the way: `weft uptime` said "1 minute ago" of a check four seconds old (it says "less
than a minute ago" now); the activity line said "found no answer under 500"; and the restarted agent above. Last
run 3 December 2026.

### 35. Each project's firewall

With the router started by `up.sh` (no trusted proxy, so this machine is the visitor):

```sh
$W projects create shop --repo acme/shop
$W firewall allow shop 198.51.100.0/24 && $W firewall block shop 198.51.100.66 && $W firewall show shop
$W deploy shop && ready shop
r shop.weft.localhost /cart -i               # 403 "This site does not take requests from your address."
sleep 75; $W logs shop | grep cron           # "GET /api/tick answered 200": the cron passes with the server's key
ls -l $E/data-a/local-key                    # -rw------- root, 64 hex characters
runc --root $E/data-a/containers/state exec <shop's container> ls $E/data-a/local-key   # no such file
```

Then the router again, as behind a proxy on this machine (`WEFT_TRUSTED_PROXIES=127.0.0.1/32`; `10.0.0.0/8,bogus`
stops it at start with "WEFT_TRUSTED_PROXIES: `bogus` is not an IP address or a range like 198.51.100.0/24"):

```sh
r shop.weft.localhost /cart -H "X-Forwarded-For: 198.51.100.4"                # 200 "shop v1 ..."
r shop.weft.localhost /cart -H "X-Forwarded-For: 198.51.100.66"               # 403: a block inside the allow wins
r shop.weft.localhost /cart -H "X-Forwarded-For: 203.0.113.7, 198.51.100.4"   # 200: the rightmost the proxy did not add
r shop.weft.localhost /cart -H "X-Forwarded-For: 198.51.100.4, 203.0.113.7"   # 403
$W firewall limit shop 3 --per 60            # then four requests as 198.51.100.4: 200, 200, 200, 429 Retry-After: 20
$W activity | grep firewall; $W uptime shop  # a line for each change by the operator's token; "22:27  up  403"
```

The router took each change within 3 seconds, and `weft mcp`'s `tools/call` of `get_firewall` gave the rules and the
limit as JSON. Uptime's checks come through the router from this machine, so the firewall answered them 403, which
counts as up (decision 0055). `weft firewall show` indented its rate-limit line differently from its rules, fixed
here.

Signed in as octocat, shop's Access tab had two rows more: "Addresses: Only 198.51.100.0/24, less 198.51.100.66." and
"Rate limit: Each address may send 3 requests a minute.", each opening its controls in place (the rules with "Take
away" beside each, a field with "Block" and "Let in"; requests and seconds with "Set the limit" and "Turn it off").
Looked at at 1280 and 390 px wide, light and dark, open and closed: nothing scrolls sideways. Last run 3 December
2026.

### 36. Background jobs

With `up.sh`'s stack and shop's repository as `repos.sh` writes it (its server logs each job's id, attempt, user agent
and whether it came with the app's own key, and answers `/api/fail` with 500):

```sh
$W deploy shop && ready shop
$W jobs enqueue shop --path /api/email --payload '{"to":"ada"}'   # done within a quarter of a second
$W logs shop | grep -E "job|/api/email"     # "job  POST /api/email answered 200 in 7 ms (job bgj_…, attempt 1)"
                                            # and the app's "job bgj_… attempt 1 as weft-jobs/1.0 with its own key"
$W jobs enqueue shop --path /api/fail --attempts 2   # answered 500; again 11 s later; then dead, 2 of 2
$W jobs enqueue shop --path /api/later --delay 20    # waiting, 0 of 5; done 20 s after it was queued
$W jobs list shop                           # each one's state, deliveries, size and last answer
```

Then as the app, inside its container (`runc --root $E/data-a/containers/state exec <shop's container> node -e ...`),
with only what it was given (`WEFT_API_URL`, `WEFT_PROJECT` and `WEFT_TOKEN`, here
`wak1.team_default.shop.production.<signature>`): `POST /v1/projects/shop/jobs` 200, delivered within a second;
counter's jobs 403 "an app's key (WEFT_TOKEN) is shop's: it may not act for another project"; a deploy and
`GET /v1/projects/shop/env/values/production` 403 "an app's key (WEFT_TOKEN) may only queue background jobs for its own
project". `weft activity` lists every `jobs.enqueue` of the operator's token and none of the app's.

shop's firewall let in only 198.51.100.0/24 (flow 35), so this machine was refused (403) and its jobs were still
delivered, with the server's own key. counter's production, frozen, was woken by a job: "answered 200 in 408 ms", the
app's start in the logs beside it. The agent started by `up.sh` delivered the five jobs left waiting from the run
before within its first seconds.

Signed in as octocat, shop's page had a Jobs tab between Metrics and Access (a project that has queued no job has
none), listing the ten jobs newest first: each path with "Done" or "Dead" beside it, then how its last delivery went,
how many deliveries it had and its payload's size ("answered 500, 21 minutes ago · 2 deliveries"), never the payload.
Looked at at 1280 and 390 px wide: nothing scrolls sideways. On a phone " · 14 bytes" first wrapped onto a line of its
own starting with the dot, then split between "14" and "bytes"; each short detail is now kept whole and each dot held
to the word before it. Last run 4 December 2026.

Again on 5 December 2026, on a production that asks people to sign in: `acme/hook` (a Python server that prints each
POST) deployed on srv_nx, `weft access protect-production hook on`, then `weft jobs enqueue hook --path /api/email
--payload '{"to":"ada"}'`. A visitor's request got 401 ("This site is open to people who sign in with GitHub"); the
job was done after one delivery ("answered 200"), the app printed `job /api/email from weft-jobs/1.0 payload
{"to":"ada"}`, and the access log counted "allowed this server's own request (a cron or a background job) from
127.0.0.1". Before the fix, the router's sign-in gate refused the server's own requests (found reading the router;
`jobs.feature` and `crons.feature` each failed for it first).

### 37. Blobs, against moto

With moto in its virtualenv
(`python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'`),
`up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, `~/.cache/weft-moto/bin/moto_server` on 127.0.0.1:5056
with a bucket `e2e-weft`, and shop's production running in its container, from a folder of its own:

```sh
$W blobs list shop                          # exit 6: "none is connected: connect one with `weft storage connect`"
echo x | $W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket e2e-weft --access-key-id x
printf 'a picture of ada' > avatar.png; head -c 3000000 /dev/urandom > export.bin
$W blobs put shop --file avatar.png --path avatars/ada.png    # "Put avatars/ada.png (16 bytes)", 18 ms in all
$W blobs put shop --file export.bin --path exports/2026.bin   # "Put exports/2026.bin (3 MiB)"
$W blobs list shop                          # PATH, SIZE, WRITTEN: both, "less than a minute ago"
$W blobs list shop --prefix avatars/ --json # the one, its size and when it was written
$W blobs list counter                       # "counter has no blobs yet. Put one with `weft blobs put counter ...`"
$W blobs get shop --path exports/2026.bin --out copy.bin   # "Got exports/2026.bin (3 MiB) into copy.bin"; cmp: the same
curl "$($W blobs url shop --path avatars/ada.png --expires 60)"   # "a picture of ada", 200, with no token
$W blobs url shop --path ../blog/secrets.txt                # exit 3: "`..` is not a part of a blob's path: ..."
$W blobs url shop --path a.txt --expires 604801             # exit 3: "a signed URL lasts from 1 second to 7 days"
$W blobs rm shop --path avatars/ada.png     # "Removed avatars/ada.png"
$W blobs get shop --path avatars/ada.png --out gone.png     # exit 5: "there is no blob at avatars/ada.png", no file left
```

boto3 listed the bucket's `weft/blobs/prj_26zyhw1gxen3rtc2/avatars/ada.png` (16) and `.../exports/2026.bin` (3000000):
the files went straight to the bucket under shop's id, and no `.weft-part` file was left beside a download. The URL
`weft blobs url` printed is moto's own address with the file's key, signed for 60 seconds. A token made with
`weft tokens create --name blobs-ci --project shop` (previews only) was refused, exit 4, "this token reaches the
previews of shop only: this changes or reads production"; one made with `--reach production` listed the blobs.

Then as the app, inside its container (`runc ... exec <shop's container> node -e ...`), with only `WEFT_API_URL`,
`WEFT_PROJECT` and `WEFT_TOKEN`: an upload signed (200) and the file put to the URL (200), fetched back by a URL it asked
for ("hello from shop"), listed under `notes/` with its 15 bytes; counter's blobs 403 "an app's key (WEFT_TOKEN) is shop's:
it may not act for another project"; production's variables 403. A preview of shop deployed from a new branch,
`feature/blobs`, was refused with its own key: 403 "blobs are production's files, and a preview runs any branch's code, so
a preview's key (WEFT_TOKEN) cannot reach them", for an upload and a listing alike.

`weft mcp` listed `upload_blob`, `blob_url`, `list_blobs` and `delete_blob`; `list_blobs` and `blob_url` answered as the
CLI does. `weft activity` listed each `blobs.upload` and `blobs.delete` of the operator's token by its route alone, none of
the app's, and no log of the stack (control plane, agent, routers, stand-ins) held a signed URL or a blob's path.
Signed in as octocat, the team's Activity tab read "the operator's token signed an upload to shop's blobs (2 times)" and
"removed a file from shop's blobs", at 1280 and 390 px wide, with nothing scrolling sideways.

moto checks no signature on a request signed in its URL, so the refusals of a URL used for another method, another file
or after it expires are proven by the S3 stand-in in `weft-adapter-s3`, which checks SigV4 as S3 does, and by
`blobs.feature`, not here. Last run 4 December 2026.

### 38. Who opened the app

With `up.sh`'s stack, shop's app answering `/who` with what it makes of the header (`tools/e2e/repos.sh`: Node's own
`crypto.verify` with the JWK in `WEFT_IDENTITY_KEY`, then `iss`, `aud` and the minute), pushed to main and to
`feature/who`, octocat a member, previews open to the team's members and production to everyone:

```sh
$W deploy shop --branch feature/who; ready shop; $W deploy shop; ready shop
r feature-who--shop.preview.weft.localhost /who        # 401: "open to people who sign in with GitHub ..."
r shop.weft.localhost /who                             # "nobody"
r shop.weft.localhost /who -H "x-weft-identity: $FORGED"                     # "nobody"
r shop.weft.localhost /who -H "x-weft-identity: $FORGED" -H "X-Weft-Identity: $FORGED"   # "nobody"
r feature-who--shop.preview.weft.localhost /who -H "x-weft-protection-bypass: $BYPASS" -H "x-weft-identity: $FORGED"   # "nobody"
```

`$FORGED` named `admin` for the right host and minute, signed by nothing the server holds. Then Chromium (Playwright,
`--host-rules=MAP *.weft.localhost 127.0.0.1:8080`) opened `http://feature-who--shop.preview.weft.localhost/who`: sent
to the GitHub stand-in, `octocat` typed in, back through the control plane to the preview, which read "octocat, checked,
for 60 s", and a `fetch` of the same page from it, a fresh header, read the same. `monalisa` got the control plane's "Not
allowed: monalisa is not allowed to open this preview ...", so no grant ever reached the router. Inside the preview's
container, `env` held `WEFT_IDENTITY_KEY={"crv":"Ed25519","kid":"1ee5b98c18aa4c80","kty":"OKP","x":"..."}` and the data
directory held only `builds/<shop>/<its revision>`: no `identity-key`, which on the server is `600 root`. No log of the
stack held an identity header.

Shop's firewall from flow 35 was taken off first (`weft firewall remove`, `weft firewall limit shop off`): it refused
this machine. Last run 4 December 2026.

### 39. Who was let in, and who was not

The stack and shop of flow 38, with its bypass token, from 02:27:57 to 02:28:00 UTC:

```sh
node signin.cjs http://feature-who--shop.preview.weft.localhost/who octocat    # "octocat, checked, for 60 s"
node signin.cjs http://feature-who--shop.preview.weft.localhost/who monalisa   # the control plane's "Not allowed"
r feature-who--shop.preview.weft.localhost /who                                  # 401
r feature-who--shop.preview.weft.localhost /who -H 'x-weft-protection-bypass: wbt_not_ours'    # 401
r feature-who--shop.preview.weft.localhost "/who?token=wst_should_not_be_logged" -H "x-weft-protection-bypass: $BYPASS"   # 3 times
r shop.weft.localhost /who                                                       # "nobody"
$W logs shop | grep ' access '
```

`weft logs shop` had monalisa's line at once, from the control plane, which refused them before any grant (`refused
monalisa (GitHub) at feature-who--shop.preview.weft.localhost as they signed in: the project's policy keeps them out`).
The 02:27 minute came 6 s after it ended, from the router through the agent: `allowed octocat (GitHub) from 127.0.0.1
at feature-who--shop.preview.weft.localhost: 3 requests`, `sent a browser to sign in ...: 2 requests` (octocat's and
monalisa's) and `refused a request with no session or token ...: 1 request` (the check that the preview was up). The
02:28 minute came 3 s after it ended: `allowed a bypass token ...: 3 requests`, `refused a bypass token that does not
work ...: 1 request` and `refused a request with no session or token ...: 1 request`. No access line held a path or
`wst_` (the app's own `web` lines print its paths, which is the app's doing), production logged nothing, and
`data-a/access/` was empty after each.

With the agent stopped (`kill -STOP`) at 02:29:15 and five requests with no session, the router wrote
`access/1796351340000.json` at 02:30:01 (`refused a request with no session or token ...: 5 requests`); `kill -CONT`
sent it within a second and removed the file. `weft mcp`'s `get_logs` for shop answered the same 8 lines among the
rest. Signed in as octocat, the dashboard's Logs tab showed them beside the app's own lines at 1280 and 390 px wide,
nothing scrolling sideways. Each minute's lines carry the minute's start, so they follow lines printed after it. Last
run 4 December 2026.

### 40. Installing the CLI from a release

The release made on this machine as the Release workflow makes it, for x86-64 Linux only (the workflow's other
builds need its runners):

```sh
apt-get install -y musl-tools
WEFT_VERSION=0.1.0-rc.1 CC_x86_64_unknown_linux_musl=musl-gcc cargo build --release --locked \
  --target x86_64-unknown-linux-musl -p weft-agent -p weft-router -p weft-control-plane -p weft-cli
# packed with the workflow's own `pack` (tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@<commit>)
# into rel/www/v0.1.0-rc.1/, with install.sh stamped by its sed line and sha256sum -- * > SHA256SUMS
python3 -m http.server 4799 --bind 127.0.0.1    # in rel/www
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/install.sh | \
  HOME=$REL/home WEFT_RELEASES_URL=http://127.0.0.1:4799 WEFT_INSTALL_DIR=$REL/home/.local/bin sh
```

The build took 4 min and made static-pie binaries (the CLI 4.9 MB, the control plane 15.7 MB), and `weft --version`
said `weft 0.1.0-rc.1`. Packing the CLI's archive a second time gave the same bytes. The install script, with no
`WEFT_VERSION` set, installed the release it was stamped with ("Installed weft 0.1.0-rc.1 as .../home/.local/bin/weft",
then that the folder is not on the `PATH` and how to add it). With one byte of the archive changed it said `... does not
match its SHA256SUMS (48db9c..., not 22edcc...): nothing was installed`, exited 1 and made no folder. Last run 4
December 2026.

### 41. The install script on a server

The release of flow 40, rebuilt with the new script and served on :4799, a control plane in memory on :4790 told
to send servers there (`WEFT_RELEASES_URL=http://127.0.0.1:4799`), and python3 serving on port 80 as an existing
web server would. `tools/e2e/systemctl` stands in for systemd, which this sandbox lacks: it starts each unit as its
`User`, with its environment files and its ambient capabilities (through `setpriv`). Since flow 52 it also runs a
unit's `ExecStartPre` before each start, starts it again `RestartSec` after it ends when `Restart=always`, and on stop
signals the main process alone when `KillMode=process`, as systemd does for the agent; flow 52's install went through it.

```sh
weft --json servers connect 127.0.0.1                     # srv_e2rp5shbmm8cvt9m
weft servers install-script srv_e2rp5shbmm8cvt9m | PATH=$STAND_IN:$PATH bash
weft servers list
pkill -f "^python3 -m http.server 80 "; weft servers install-script srv_e2rp5shbmm8cvt9m | PATH=$STAND_IN:$PATH bash
# one byte of weft-0.1.0-rc.1-x86_64-unknown-linux-musl.tar.gz changed
weft servers install-script srv_e2rp5shbmm8cvt9m | PATH=$STAND_IN:$PATH bash
```

The first install took 11 s and said `port 80 is held by python3, so Weft's router takes 8081 instead` (8080 is the
stack's router), then that the router listens on 8081 and 443 and what to forward to it, `/.well-known/acme-challenge/`
included. `ss` showed `weft-router` on 0.0.0.0:8081 and 0.0.0.0:443, both processes ran as `weft`, `router.env`
held the two ports, `agent.env` (0640, root:weft) told the agent `WEFT_ROUTER_URL=http://127.0.0.1:8081`, and
`weft servers list` showed the server online with agent `0.1.0-rc.1`. With port 80 freed, the second install kept
8081 and 443 and restarted both (new process ids). With the agent archive changed it said `weft-0.1.0-rc.1-...tar.gz
does not match http://127.0.0.1:4799/v0.1.0-rc.1/SHA256SUMS: nothing was installed`, exited 1, and the installed
`weft-agent` kept its time. Last run 4 December 2026.

### 42. Self-hosting in one command

The release of flow 40, its control plane archive packed with the dashboard's build beside `weft-control-plane` and
`weft`, and `self-host.sh` stamped with its version, served on :4799. The stack of the other flows runs beside it, so
ports 4700 to 4703 are taken. The database is a new one in the stack's Postgres (`CREATE DATABASE weft_selfhost`),
which this sandbox can run without systemd. `tools/e2e/systemctl` stands in for systemd, as in flow 41, and the
first deploy clones through the GitHub stand-in.

```sh
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/self-host.sh | PATH=$STAND_IN:$PATH WEFT_RELEASES_URL=http://127.0.0.1:4799 \
  WEFT_ADDRESS=127.0.0.1 WEFT_DATABASE_URL=postgres://weft@127.0.0.1:55432/weft_selfhost bash
echo WEFT_GIT_BASE=http://127.0.0.1:4701 >> /etc/weft/agent.env && systemctl restart weft-agent   # the stand-in
export WEFT_API_URL=http://127.0.0.1:4704 WEFT_TOKEN=$(cat /etc/weft/token)
weft projects create hello --repo acme/site && weft deploy hello
curl -H 'Host: hello.127-0-0-1.sslip.io' http://127.0.0.1/
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/self-host.sh | PATH=$STAND_IN:$PATH WEFT_ADDRESS=127.0.0.1 bash   # again
```

The first run took 11 s. It said `port 4700 is held by weft-control-pl, so the control plane takes 4704 instead`,
waited for it to answer with its own token, connected this server (`srv_31r6h3022m20722q`), ran the install script
the control plane made for it, waited for it to call in, and printed the dashboard's address, the apps' names under
`127-0-0-1.sslip.io`, where the token is, the steps for GitHub sign-in and the warning about plain HTTP.
`control-plane.env` and `token` were 0600 root, the control plane ran as `weft-control-plane` and the agent and router
as `weft`, the router on 80 and 443, the dashboard answered 200 at :4704, and `weft servers list` showed the server
online with agent `0.1.0-rc.1`. The site answered `<h1>site v1</h1>` with its own header 0.54 s after `projects
create` (it has no build step). Run again with no settings given (16 s), it kept the token and the key (the same
digests), `WEFT_LISTEN=0.0.0.0:4704`, the database, the releases address, the server and two lines added by hand to
the settings, restarted the control plane (a new process id), and the deployment was still listed and served. With
one byte of the control plane's archive changed it said `... does not match its SHA256SUMS (00f93e..., not 82fb1e...):
nothing was installed`, exited 1, left `weft-control-plane` as it was, and removed its download folder.

The first try found two faults, both fixed before the runs above: a port held by a program named like the control
plane counted as free, so it chose 4700, where the stack's control plane was; and the wait took the stack's `/healthz`
for its own. Any holder now counts, and the wait is for an answer to its own token. Postgres from the system's packages
(the default) is not run here: it needs systemd to start it. Last run 4 December 2026.

### 43. platform.json

A repository of its own in the stand-in's git, `acme/conf`: `server.js` answering with the path it was asked for,
`worker.js` logging every 20 s, and a `vercel.json` with a build command that would say it ran. Its `platform.json`:

```json
{
  "$schema": "https://weft.sh/schema/platform.json",
  "processes": { "web": "node server.js", "worker": "node worker.js",
                 "release": "node -e \"console.log('release: migrations ran')\"" },
  "rewrites": [{ "source": "/old-api/:path*", "destination": "/api/:path*" }],
  "headers": [{ "source": "/(.*)", "headers": [{ "key": "x-weft-config", "value": "platform.json" }] }],
  "crons": [{ "path": "/api/tick", "schedule": "* * * * *" }],
  "build": { "env": { "SITE_NAME": "Conf", "API_TOKEN": "not-a-real-one" } }
}
```

```sh
$W projects create conf --repo acme/conf && $W deploy conf && ready conf
$W deployments list conf
r conf.weft.localhost /hello -i; r conf.weft.localhost /old-api/users
$W logs conf
```

It was ready within seconds. The deployment carried two warnings: ``platform.json: build.env.API_TOKEN: is committed
in plain text, and its name says it is a secret: set it with `weft env set` instead ...``, and ``vercel.json: (whole
file): present, but platform.json takes precedence, so it is not used``. `/hello` answered 200 with `x-weft-config:
platform.json`, and `/old-api/users` reached the app as `/api/users`. The logs showed `release: migrations ran` in the
build before the app took traffic, `worker: started` and `worker: still working` every 20 s, and `GET /api/tick
answered 200` at the top of each minute. `vercel.json was used` appeared nowhere.

Then a commit that misspelt `destination` as `destinaton`: the deploy failed, saying ``platform.json:
`rewrites[0].destinaton` is not a key Weft knows``, and production went on answering. The first run of this said
`` `rewrites[0].destination` is required `` instead, which is true but points away from the typo. The checker now
looks at the keys an object has before the keys it lacks. With the typo fixed, the next deploy was ready and
`/old-api/orders` reached `/api/orders`. In the checkout, with `"devCommand": "node server.js"` added, `weft link`
found the project from its `origin`, and `weft dev` said `conf runs at http://conf.localhost ...: node server.js`
and answered there. Last run 4 December 2026.

### 64. An app built from its Dockerfile

An in-memory control plane on :4790, an agent srv_dk and its router on :8090, first both run as `wefttry`, an
ordinary user with subordinate ids (as an installed agent runs as `weft`), with data in `/tmp/wd`; then both as root,
with data in `/tmp/wr`. acme/box, a bare repository the agent reads (`WEFT_GIT_BASE=file://...`), holds a Dockerfile
and a Node server that listens on 3000 whatever `PORT` says:

```dockerfile
FROM node:22-alpine
ARG GREETING=unset
WORKDIR /app
COPY . .
RUN echo "built with GREETING=$GREETING" > /app/built.txt && chown -R node:node /app
EXPOSE 3000
CMD ["node", "server.js"]
```

```sh
weft projects create box --repo acme/box
weft env set box GREETING "hello from a build variable"
weft deploy box; weft deployments logs box <its id>
r(){ curl -s -H "Host: box.weft.localhost" "http://127.0.0.1:8090$1"; }
r /hello; r /reach                   # /reach: whether 127.0.0.1:4790, the control plane, answers from inside
weft deploy box                      # again, with requests every 50 ms through the router
weft projects update box --freeze-production 1    # then wait, then r /woken
kill -TERM <agent>; r /no-agent      # then the agent again
```

As `wefttry`, the agent said "Dockerfiles are built with buildah". The build ran `buildah build` as that user: the
seven steps in the build log, the `RUN` with its `chown` through the subordinate ids, and `GREETING` as the build
argument (buildah named the variables the Dockerfile left undeclared, `WEFT_TOKEN` among them, never a value). It was
ready 9 s after the deploy, with the base image already in that user's store. Through the router: "Hello from the
image at /hello: built with GREETING=hello from a build variable; uid 0; PORT=3000; os Alpine Linux v3.25", with no
`WEFT_AGENT_TOKEN` and none of the server's folders (the `/home` it saw is the image's own, which holds `node`), and
`/reach` was refused (`ECONNREFUSED`). pasta, the holder and `node` ran as `wefttry`: the app and the holder shared one
user namespace (`0 995 1`) and one network, the app had no capabilities, and pasta listened on `127.0.0.1` alone. The
next build took 2 s on cached layers; 637 requests during the switch to it were all 200, and the old pasta, holder and
app were gone. `weft logs box` showed the app's own lines. Frozen after a minute idle, nothing of it ran; the next
request woke it in 0.16 s. Run again with the holder started through `sh` (dc92861), it was ready 4 s after the
deploy, kept answering with its agent stopped, and the agent started again kept the same processes.

As root, the first deploy failed on git's "dubious ownership" of a repository the test had left owned by `wefttry`;
owned by root, the build pulled `node:22-alpine` from Docker Hub and built, and runc refused to start it ("error
preparing rootfs: remount-private ... .weft-image/rootfs ... permission denied"). buildah had made `.weft-image` for
root alone (0700), and runc's first process, which runs as the app's user in the namespace pasta makes, could not pass
through it. The buildah adapter now makes those folders as every folder of a build is made, and the runc adapter
names a folder closed to the app's user. Then it was ready 5 s after the deploy: pasta, the holder and `node` ran as
`nobody` (namespace `0 65534 1`, no capabilities, no new privileges), held to 512 MB, one CPU and 1024 processes;
470 requests during a redeploy were all 200.

Then installed as a customer's server is: a control plane on :4790 handing out release 0.3.1 from a folder
(`WEFT_RELEASES_URL=file:///srv/releases`), and the script `weft servers install-script` prints piped to `bash`
through the systemd stand-in (`tools/e2e/systemctl`), done in 11 s. It put in buildah, passt and uidmap with the rest, made the `weft` user
and gave it subordinate ids after every range already in `/etc/subuid` and `/etc/subgid` (`weft:1000065536:65536`,
past an LXD range), and the agent, running as `weft`, said "Dockerfiles are built with buildah". The same deploy was
ready within a minute, through the router on port 80: "built with GREETING=hello from a build variable; uid 0;
PORT=3000; os Alpine Linux v3.25; agent token not seen", with pasta, the holder and `node` running as `weft`.
`weft-uninstall` stopped them all and took the user, its subordinate ids, `/var/lib/weft` and its image store with it,
leaving the control plane's own files in `/etc/weft` as they were. Last run 5 December 2026.

Run again on 22 December 2026 with decision 0220's wall, as an ordinary user and then as root, the Dockerfile given two
more steps: one adding a line to a file in `RUN --mount=type=cache,target=/cache`, one asking with `wget` for the
control plane at 127.0.0.1, for `169.254.169.254` and for `100.100.100.200`, listing the agent's data folder and
counting the variables named `WEFT_`. Both runs answered alike: ready after 8.8 s and 10.1 s; the control plane
"Connection refused", the other two "Permission denied", the data folder "No such file or directory", no such variable.
A second commit was ready in 4.6 s and 4.8 s on cached layers, the cache folder holding the first build's line; all 390
and 400 requests during it were 200; the app answered with its agent stopped, and once it was back. The same script on
`main` ran the apps as plain processes: its pasta could not give a network an IPv6 address on this kernel, which has no
IPv6, and the build step reached the control plane.

### 65. Apps held to their limits by an agent that is not root

The stack of flow 64 (an in-memory control plane on :4790, srv_dk's agent and router on :8090, acme/box from its
Dockerfile), with the agent run as `wefttry`, an ordinary user as an installed agent's `weft` is, then as root.

```sh
weft projects create box --repo acme/box && weft env set box GREETING "hello from a build variable"
weft deploy box
curl -H "Host: box.weft.localhost" http://127.0.0.1:8090/hello
```

This sandbox's cgroups are v1 and its first process is not systemd, so no cgroup can be handed to a user here. As
`wefttry`, the agent said why, and ran its apps and builds in containers all the same:

```
 WARN apps run in containers, isolated but held to no limits: the agent is not root engine="runc" error="the server's cgroups are not cgroup v2, where a cgroup can be handed to a user"
 WARN builds run in containers, isolated but held to no limits: the agent is not root engine="runc" error="the server's cgroups are not cgroup v2, where a cgroup can be handed to a user"
 INFO Dockerfiles are built with buildah
```

The deploy was ready, and box answered through the router, 200: "built with GREETING=hello from a build variable;
uid 0; PORT=3000; os Alpine Linux v3.25; agent token not seen". As root, the agent said "apps run in containers, each
held to its limits" and "builds run in containers, each command held to its limits".

The cgroup systemd hands an installed agent (cgroup v2, systemd 254 or later, the unit's `Delegate=cpu memory pids` and
`DelegateSubgroup=agent`) is checked by the runc adapter's `delegation::on_systemd::` tests, which run as root on CI's
runner (Ubuntu 26.04) and nowhere `cargo xtask` cannot find one: a unit made as the install makes the agent's runs runc
as `nobody` with the `config.json` the adapter writes for an agent that is not root and was handed that unit's cgroup;
the container's `memory.max`, `pids.max` and `cpu.max` must hold its limits, a `runc update` as `nobody` must raise
them, and a restart of the unit must leave the container running, with the new main process in the agent's subgroup,
and held to its raised limits again once the limits the runtime kept are set, as the next agent sets them: CI found
that systemd's restart leaves them at `max` (decision 0078).

By hand, with the agent as root: box's production container was held to 512 MB (`memory.limit_in_bytes` 536870912,
and `512 1000 1024` kept in its `.limits` file). Its limit was set to 300 MB behind the agent's back and the agent was
stopped and started again; the app's one process ran on, the new agent set 536870912 again, and box answered 200.
Last run 5 December 2026.

## Not run here, and why

The cloud sandbox these runs are made in cannot reach these, so they are covered by contract suites against
stand-ins and wait for a run on a real machine:

- Signing in with GitHub itself, and preview sign-in through it: needs a GitHub OAuth app. Weft's side of both runs
  against the stand-in (flow 38, and the dashboard's features).
- Weft's GitHub App on GitHub itself: needs a registered App. Weft's side of the calls runs against a stand-in
  (flows 23 and 79).
- Pull request comments on GitHub itself: needs a token, or a registered App with "Pull requests: Read and write",
  and a repository to comment on (flows 72 and 79 ran against the stand-in).
- Servers made in a real cloud booting and calling in, and the autoscaler acting on them: needs a DigitalOcean,
  Hetzner or Vultr account. Weft's side of the calls runs against a stand-in (flow 19).
- Importing from Vercel's own API: needs a Vercel token. Weft's side of the calls runs against a stand-in (flow 20).
- Certificates over ACME from a real authority: needs one the sandbox may reach. Pebble, Let's Encrypt's test
  authority, issues them on GitHub's runner (`.github/workflows/pebble.yml`, decision 0101; green since 7 December).
- The install over SSH to the end, and self-hosting, with systemd itself and Postgres from the system's packages:
  need a server with systemd (flows 41 and 42 run both scripts to the end under a stand-in, with the stack's Postgres).
  The VM matrix runs the first on fresh Ubuntu 24.04, 26.04 and Debian 13 machines, x86-64 and arm64 (decision 0124),
  and the timed suites the second on GitHub's runners (decision 0123).
- An installed agent, not root, holding its apps to their limits in the cgroup systemd hands it: needs cgroup v2 and
  systemd 254 or later. The runc adapter's `delegation::on_systemd::` tests run it on CI (flow 65 runs the rest here).
- The Release workflow itself, its arm64 and macOS builds, the SBOM and the attestations: need GitHub's runners and a
  release to make (flow 40 makes the x86-64 Linux one here). Its rehearsal (decision 0060) runs all but the
  attestations and the publishing on GitHub's runners.
- A frozen app snapshotted as `nobody`, as it is on a server: this sandbox's root lacks `CAP_SYS_RESOURCE`, which
  CRIU needs (flow 31 used a scratch build with apps as root). The adapter's snapshot tests run it on CI.

### 44. The whole product from the browser, as a new team

Driven by hand in Chromium (Playwright, a browser profile kept between steps, every console error and failed request
noted), against the stack with open sign-up, the site's build served on :4321 and moto as the bucket. Someone new,
monalisa, starts at the site and does everything from the dashboard; their server is a second agent (its own data folder)
whose router answers on 127.0.0.1:8081, as the install script gives one whose ports 80 and 443 are taken. Browsers
resolve `*.localhost` to this machine, so `http://mona-shop.weft.localhost:8081` reaches their router.

The site's "Deploy with GitHub" led to sign-in; signing in as monalisa made them a team of their own. Servers: connected
`deploy@127.0.0.1:2222`, the form closed saying to add Weft's key and install from the server's row, and the row showed
the command once; their agent, started with the token from the install script, showed online. Storage: connected
`mona-weft` under `weft`, the form closed with the check's result, and the secret was in no field. Projects: making
mona-blog from `acme/shop` opened its page 68 ms after Deploy was pressed, and it was Ready in production at
`mona-blog.weft.localhost` 2.6 s after; mona-shop's variable `GREETING` reached the app on the next deploy, the page never
showing its value. Its `feature-chat` preview sent a visitor to the GitHub stand-in and, signed in as monalisa, back to
`:8081` and the app ("shop v2-chat greeting=hello-from-the-dashboard"), kept on a reload; mallory was refused in plain
words. Roll back took one click and promote the next, each in the activity log; a domain added said where to point its
DNS; Logs followed new lines live; Metrics showed the requests, p95 and memory; Access and Settings read their state in a
sentence each. A token for mona-shop was shown once and gone after a reload. A Hetzner account (the stand-in) made a
server, shown provisioning, destroyed after typing its id. Importing `storefront` from Vercel made mona-store and named
what it left behind. hubot, a second new team with no server, made hubot-site and landed on its page waiting: "no
server yet: connect one, and the build starts on it". Every page at 1280 and 390 px wide (deviceScaleFactor 2): nothing
scrolled sideways and no console errors, but for the 401 the session check gets before sign-in.

Four faults found, each fixed with a test that failed for it first: the preview's sign-in sent the browser back without
the router's port, to an error page; the server, bucket, cloud and deploy forms stayed open beside an answer the page
showed anyway (the add-key command twice); making a project did not deploy it; and a team with no server was told to
label one. Still open, for the maintainer: no way to remove a server connected over SSH (`servers.destroy` is for cloud
servers), a domain's answer names no record (`CNAME` to production's name, or `A` to its server), the production branch
is always `main`, and builds run outside any container, as the agent's user. Since closed: builds in containers (flow
45), removing a server (flow 46), a domain's record (flow 47) and each project's production branch (flow 48). Last run
4 December 2026.

### 45. Builds in containers

```sh
tools/e2e/repos.sh && tools/e2e/up.sh && source tools/e2e/env.sh   # the agent says "builds run in containers, each command held to its limits"
$W projects create probe --repo acme/probe && $W deploy probe && ready probe
r probe.weft.localhost /index.txt          # what the build saw
$W deployments logs probe <its id>         # "$ npm install", "$ npm run build": the repository's words, never runc's
runc --root $WEFT_E2E/data-a/build-containers/state list   # empty: each command's container goes with it
```

`acme/probe` installs `left-pad` from npm, then its build looks for what it must not see and serves what it saw. On srv_a
(the agent as root): "built as uid 65534" in its checkout, `left-pad` installed through the server's proxy, "cannot read"
for `$WEFT_E2E/agent-token`, `/etc/weft/agent.env` (flow 41 left a real one on this machine) and `/etc/shadow`, nothing
of the agent's data but the folders leading to its own checkout, and 8 processes, all its own. Its checkout and
`node_modules` are nobody's afterwards, and its app ran as nobody. Restarted with `WEFT_BUILD_TIMEOUT_SECONDS=8`, a branch
whose build starts with `sleep 60 & sleep 60` failed after 9 s with "`npm run build` ran past its 8s time limit", and no
`sleep 60`, container, bundle or `/tmp` was left. The shop (flow 2) built and answered "shop v1 greeting=hello
path=/cart" from its container as before.

Then a second agent, srv_n, as `nobody` (`runuser -u nobody`, its token read by `sh` from a file only nobody may read,
never on a command line): "builds run in containers, isolated but held to no limits: the agent is not root". `probe2`, the
same repository with `PROBE_FILE` set to that token file, was placed on it (the most free memory): "built as uid 0", root
of its own user namespace, mapped to nobody, whose files its build left; and "cannot read" the token file, which nobody
itself reads. Its first deploy failed with "self-signed certificate in certificate chain": this sandbox's proxy CA lives in
`/root`, which nobody cannot read, so it was not shown to the build; with a copy nobody could read, it passed. A server's
agent reads its own CA files.

This closes flow 44's open point about builds: before, a build ran as the agent's own user, outside any
container, and could read the agent's token. Last run 4 December 2026.


### 46. Removing a server

The stack's control plane on Postgres, given the release of flow 40 (`WEFT_RELEASES_URL=http://127.0.0.1:4799`), and a
real sshd on 127.0.0.1:2222 that lets root in by key alone, with `tools/e2e/systemctl` first on its sessions' `PATH`
(`SetEnv`) and `/run/systemd/system` made for the install's check, both because this sandbox has no systemd. This
machine still held flow 42's self-hosted control plane settings in `/etc/weft` (`control-plane.env`, `token`, `server`).

```sh
weft --json servers connect 127.0.0.1 --port 2222 --user root --keep-key   # its key added to sshd's authorized keys
weft servers install srv_18bgw9603gc3rsav                       # over SSH, pinning the host key
setpriv --reuid weft --regid weft --clear-groups sleep 3600 &   # an app that outlives its agent, as apps do
weft servers remove srv_18bgw9603gc3rsav
weft servers list; weft servers install-script srv_18bgw9603gc3rsav; weft servers remove srv_18bgw9603gc3rsav
```

The install took 8 s and the server came online with agent and router as `weft`. With the server's key the agent's
routes answered 200. `weft servers remove` took 1.7 s: "Removed srv_18bgw9603gc3rsav and took Weft off it." Afterwards
`weft` ran nothing and no longer existed; `/var/lib/weft`, the agent's and router's settings, units and binaries and
`weft-uninstall` itself were gone; `/etc/weft` stayed, owned by root again, its self-host files byte for byte as they
were. The server listed as `removed`; its key got 403 "srv_18bgw9603gc3rsav was removed from its team: Weft no longer
answers its agent or hands it anything" from routes, storage and claim, and an agent started with it said so on every
turn; `install-script` exited 5 (Weft forgot its key) and removing it again exited 6, "was removed already".

A second server installed the same way, then sshd stopped: removing it exited 0, said "its agent is answered no more"
and "Weft could not take itself off srv_dvjm5mczxdgn3fep (could not reach the server over SSH: 127.0.0.1:2222:
Connection refused (os error 111)): run `sudo weft-uninstall` on it", and its still running agent's key got 403. The
`weft-uninstall` the install left there, run by hand, took 2 s and left the machine as the first removal did. A server
connected but never installed, removed through `weft mcp`'s `remove_server`, answered `taken_off: false` and listed as
`removed`, its agent `-` and last seen `never` (it first read "499002h ago", the epoch its record keeps for never). srv_a, running shop and probe, was refused with exit 6, "srv_a runs 3 app(s) ... it is kept", and kept
serving.

Before this run, `weft-uninstall` removed all of `/etc/weft`: on a self-hosted box that is the control plane's
`WEFT_SECRET_KEY`. It now removes only what the install made, and `self-host.sh` connects a removed server afresh.

The same from the dashboard, signed in as monalisa, at 1280 px and at 390 px: Servers, "Add a server", connect
`root@127.0.0.1:2222`, add the key it shows, "Install over SSH", then "Remove" on its row, typing its id. At 1280 px
the install answered in 3.8 s and removing said "Removed srv_cbabx6y9dg1rate4 and took Weft off it.", the row gone.
At 390 px, with sshd stopped before removing, it said "Removed srv_rtmvnaeh3pkymtf2: its agent is answered no more.
Weft could not take itself off srv_rtmvnaeh3pkymtf2 (could not reach the server over SSH: 127.0.0.1:2222: Connection
refused (os error 111)): run `sudo weft-uninstall` on it", the command drawn as code; `weft-uninstall` run there by
hand took Weft off and left `/etc/weft`'s self-host files as they were. Neither width scrolled sideways or logged an
error. The first try blanked the page right after "Install over SSH" had worked: the API leaves `warnings` out when
there are none and the page read them as always there. The SDK's types now mark every field the API may leave out as
optional, held by a test against the contract.
Last run 4 December 2026.

### 47. A custom domain's DNS record

The stack (`tools/e2e/up.sh`: its control plane publishes Weft's names, answering DNS on :5353), `shop` in production
on srv_a, which says it is at 127.0.0.1 (`WEFT_DNS_PRIVATE_ADDRESSES=1`), and `quiet`, whose build fails, so it runs
nowhere.

```sh
$W domains add shop app.shop.example
$W domains list shop
$W --json domains list shop
$W domains add quiet shop-quiet.example
r www.shop.example /cart; r shop.example /cart
```

Adding `app.shop.example` said "Added app.shop.example to shop. Make this record at the DNS provider for shop.example:",
then `CNAME  app  shop.weft.localhost`, then "Production answers on https://app.shop.example once it resolves." The list
gave a row per record: `app.shop.example CNAME app shop.weft.localhost`, `shop.example A @ 127.0.0.1` (an apex cannot
be a CNAME, so it gets the address of the server production is placed on) and `www.shop.example CNAME www
shop.weft.localhost`; as JSON each domain carries `records`, each with `type`, `name`, `zone` and `value`. `weft mcp`'s
`list_domains` answered the same. For `quiet`, `shop-quiet.example` said "quiet runs on no server yet, so there is no
address to point shop-quiet.example at: `weft domains list quiet` shows the record to make once it does.", and its row in
the list read `- - once quiet runs on a server`, while `www.quiet.example` still got its CNAME to `quiet.weft.localhost`,
which points wherever quiet will run. Weft's name server on :5353, asked directly, answered `shop.weft.localhost` with
127.0.0.1 (TTL 60) and refused `www.shop.example` (REFUSED: it is the customer's zone, not Weft's). The router answered
both custom names with "shop v1 greeting=hello path=/cart".

Then the Domains tab at 1280 px and at 390 px, signed in as monalisa: adding a domain said "Added app.shop.example. Make
the record below at the DNS provider for shop.example: production answers on app.shop.example once it resolves.", each
row showing its record under Type, Name and Value, and quiet's row said "Once quiet runs on a server, this says which DNS
record to make." Neither width scrolled sideways or logged an error. Looking at the first screenshots found two faults:
the sentence naming the zone repeated above every row, and each row's columns sat where its own text pushed them, so no
two rows lined up. The table now has fixed columns and the sentence is its caption for screen readers alone; at 390 px
its Type and Name columns narrow, so a value like `shop.weft.localhost` stays on one line. Last run 4 December 2026.

### 48. A project's production branch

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

### 49. Personal tokens run out

The stack, its control plane restarted on the new build against the stack's Postgres, which applied migration 0035 (the
stack had one agent token and no personal one). The backfill was replayed inside a transaction, rolled back, on two
personal rows written as a control plane before it would: one made 200 days ago was given 30 days from now, one made 10
days ago 80 days, 90 from when it was made.

```sh
WEFT_CONFIG_DIR=<a folder of its own> weft login --no-browser   # its page followed through the GitHub stand-in as octocat
WEFT_CONFIG_DIR=... weft whoami; $W tokens list
# the token's personal_expires_at set a second into the past in Postgres
WEFT_CONFIG_DIR=... weft projects list; $W tokens list
WEFT_CONFIG_DIR=... weft login --no-browser; WEFT_CONFIG_DIR=... weft projects list
```

`weft login` said "Signed in as octocat. Your token is kept in .../credentials.json; it works for 90 days, then run
`weft login` again.", and the browser's redirect to the CLI carried `expires_at` (4 March 2027) and `days=90` beside the
token. `weft whoami` said "octocat (a member of this team)"; `weft tokens list` listed it as "(weft login) ... octocat
for 90 more days" beside the agent token's "for 30 more days". Once its moment had passed, `weft projects list` with it
was refused ("send `Authorization: Bearer <token>` with a valid token: run `weft login`, ...", exit 4) and the list said
"stopped". `weft login` again made a token that listed the projects. The dashboard's team tokens, signed in as octocat,
read "Reaches everything its person may do, for 90 more days · octocat's" for the new one and "stopped" for the old one,
which was then revoked. Last run 4 December 2026.

### 50. Function time limits

The stack's agent on the new build (and restarted with `WEFT_MEMORY_MB=16384`, as srv_a's 2 GB was taken by the
projects earlier flows left). `acme/slowfn`, a repository made for the run whose build writes `.vercel/output` with five
Node functions: `render` (every other path), `api/stuck` (never answers), `api/slow` (answers after 2 s, its own
`.vc-config.json` giving it 3), `api/streams` (writes a chunk and never ends) and `api/late` (answers after 2 s), the last
two given 1 s by their own `.vc-config.json`. Its vercel.json gives `api/stuck.js` 1 s, and 5 s to `lib/*.go`.

```sh
$W projects create slowfn --repo acme/slowfn && $W deploy slowfn; ready slowfn
cat <the build>/.weft/function-limits.json
for p in / /api/slow /api/stuck /api/streams /api/late; do r slowfn.weft.localhost $p -w ' [%{http_code}]'; done
r slowfn.weft.localhost /after; $W logs slowfn
```

The deployment was ready with one warning, "vercel.json: functions.lib/*.go: names none of this build's functions". The
limits beside the host read `{"api/slow":3,"api/stuck":1}` on the first build. Through the router: `/` answered at once;
`/api/slow` "slow but in time" after 2.0 s; `/api/stuck` 504 "The function ran past its 1s time limit." after 1.0 s;
`/api/streams` "first chunk" then cut off at 1.0 s (curl exit 18); `/api/late` 504 at 1.0 s, and `/after`, asked once it had
ended, still answered. `weft logs slowfn` said "function api/stuck ran past its 1s time limit (maxDuration)", and the same
of `api/streams` and `api/late`. Last run 4 December 2026.

### 51. Deploys the project's own rules skip

The stack's control plane and agent on the new build (migrations 0036 and 0037 applied). `acme/skipper`, a repository
made for the run: its build copies `src/page.html` to `public/`, and its vercel.json turns off `docs/*` with
`git.deploymentEnabled` and has the ignoreCommand `echo "ignoreCommand on $VERCEL_GIT_COMMIT_REF at
$VERCEL_GIT_COMMIT_SHA ($VERCEL_ENV), as $(id -un)"; git diff --quiet HEAD^ HEAD -- src`. Each push is delivered as
GitHub sends it, signed with the stack's webhook secret by a few lines of Python that read it from
`$WEFT_E2E/webhook-secret`.

```sh
$W projects create skipper --repo acme/skipper
# push v1; commit README.md alone, push; commit src/page.html (v2), push; push branch docs/intro and deliver it twice
$W deployments list skipper; $W logs skipper; r skipper.weft.localhost /
$W deploy skipper --branch docs/intro
```

The first push built: its log shows the command, then "ignoreCommand on main at 4b3bfbd… (production), as nobody" and
"fatal: bad revision 'HEAD^'" (a first commit has no parent, so it builds, as on Vercel). The README-only push went
"skipped", with "skipped: `echo …; git diff --quiet HEAD^ HEAD -- src` exited 0: vercel.json's ignoreCommand skips this
deploy" under it; `skipper.weft.localhost` still answered "skipper v1", and the server kept the skipped deploy's build log
but not its checkout. The v2 push built and went live ("skipper v2"). `docs/intro` went "skipped" with "vercel.json's
git.deploymentEnabled turns off deploys of `docs/intro`", and delivered again answered `{"deployments":[]}`. The
README-only push delivered again after v2 did deploy (main's newest deploy was v2 by then, decision 0007), and its own
ignoreCommand skipped it, production staying on v2. `weft deploy skipper --branch docs/intro` ran no ignoreCommand and
was ready. The dashboard's deployments list shows each skipped one in grey with what skipped it and nothing to
promote, at 1280 and 390 px, with no sideways scroll. The checkout in the build container is the build user's
(`nobody`), so git trusted it even without the `safe.directory` it is given. Last run 4 December 2026.

### 52. Agents update themselves

A control plane on the stack's Postgres (database `weft_au7`, so it keeps its server across restarts) on :4795, restarted
by `up.sh <version>` to name each release (`WEFT_RELEASE_VERSION`, `WEFT_RELEASES_URL=http://127.0.0.1:4798`). An Ed25519
key made for the run with `openssl genpkey -algorithm ed25519` stands for Weft's, and another for someone else's; the
run's folder is 0700 and the keys and tokens in it 0600, never printed. 0.2.0 and 0.2.1 are this tree's agent and router
built with `WEFT_VERSION` and `WEFT_RELEASE_PUBLIC_KEY` set to the run key's public half; 0.2.2's agent is a script that
says "this release does not start" and exits 1, beside 0.2.1's router; 0.2.3 is 0.2.1 signed with the other key. Each is
published as the Release workflow publishes it (`publish.sh`: the archive, `SHA256SUMS`, and `SHA256SUMS.sig` made by
`openssl pkeyutl -sign -rawin`) and served by `python3 -m http.server`. `tools/e2e/systemctl` stands in for systemd.

```sh
./up.sh 0.2.0
weft --json servers connect 127.0.0.1                    # srv_vmx2nm3171pdzmy9
weft servers install-script srv_vmx2nm3171pdzmy9 | PATH=$STAND_IN:$PATH bash
./up.sh 0.2.1; weft servers list; weft agents rollout
./up.sh 0.2.2; weft agents rollout
./up.sh 0.2.0; weft agents halt
./up.sh 0.2.3; weft agents rollout
PATH=$STAND_IN:$PATH weft-uninstall
```

The install unpacked 0.2.0 into `/var/lib/weft/releases/0.2.0` with `current` pointing at it, removed an older install's
`/usr/local/bin/weft-agent`, and put the watchdog at `/usr/local/lib/weft/agent-trial` (root's, 0755); the agent's unit
has `StartLimitIntervalSec=0`, the watchdog as `ExecStartPre` and `ExecStart=/var/lib/weft/releases/current/weft-agent`.
Both ran as `weft` from 0.2.0, and the agent said "this agent takes the releases Weft signs, as the control plane names
them". Named 0.2.1, it was running it 28 s later: `took a release: stopping for it to start, the apps keep serving
version="0.2.1"`,
the stand-in starting it again (the watchdog counting the trial's first start), `current` at 0.2.1, `previous` at
0.2.0, the process's executable under 0.2.1 and `trial` gone once its claim was answered; the router stayed on 0.2.0,
and `weft agents rollout` said "0.2.1 reaches every server: 1 of 1 server(s) run it". Named 0.2.2, the
agent took it and the stand-in started it three times, each saying "this release does not start"; on the fourth start
the watchdog said "release 0.2.2 was started three times and never called in: went back to 0.2.1", the agent ran 0.2.1
again, and 33 s after the control plane named 0.2.2 the rollout read "0.2.2 is halted (srv_vmx2nm3171pdzmy9 did not run
0.2.2: it was started three times and never called in)". `went-back` stayed until a claim carrying it was answered, then
went. Taking 0.2.2 had pruned 0.2.0, leaving 0.2.1 and 0.2.2. Named 0.2.0 again, the server took it and called in (0.2.2
pruned); `weft agents halt` answered "0.2.0 is halted (halted with `weft agents halt`)", and 41 s later the agent said
"went back to the release before, as the control plane said" and ran 0.2.1, with no `previous` left. Named 0.2.3, the
rollout halted within 5 s: `did not move error="http://127.0.0.1:4798/v0.2.3/SHA256SUMS is not signed with Weft's
release key"`, nothing of 0.2.3 kept and the agent still 0.2.1. `weft-uninstall` stopped both, removed `/var/lib/weft`,
`/usr/local/lib/weft`, both units and the `weft` user, and `/etc/weft`'s self-host files checked unchanged against their
sums. As 0.2.1 first started the agent said "cannot keep apps.json: No such file or directory": two of its threads had
saved it at once through the same temporary file. They now take turns, a test of eight threads saving
together failing without that, and a torn file can no longer leave the next agent nothing to take over. Last run 4
December 2026.

### 53. SSH keys: a one-time password, rotate and revoke

A control plane on :4790 handing out flow 40's release (with `WEFT_SSH_PRIVATE_ADDRESSES=1` since decision 0111),
and a second real sshd on 127.0.0.1:2223 that takes passwords
and lets in one throwaway user, `wefttest`, who has a key of their own in `authorized_keys` and may use sudo (with
`tools/e2e/systemctl` first on sudo's path, as in flow 46). Passwords and keys were made for the run, read from files
and never printed (decision 0070). Since decision 0251 Weft gives the key up within a minute of the agent's first call, so
connect with `--keep-key` to rotate and revoke a key that is held:

```sh
weft servers connect 127.0.0.1 --port 2223 --user wefttest --keep-key
WEFT_SSH_PASSWORD=... weft servers install srv_3m2k93y80vksbavw --password   # no key added by hand
weft servers rotate-key srv_3m2k93y80vksbavw; weft servers revoke-key srv_3m2k93y80vksbavw
weft servers rotate-key srv_3m2k93y80vksbavw   # with no key held: prints the command that adds the new one
# with sshd stopped: rotate-key, then revoke-key; then a wrong password, none, and one on the command line
```

The password install took 3.5 s: sshd logged one password sign-in, then only keys; Weft's line sat beside the user's
own, and the server came online with agent 0.1.0-rc.1. The password was in none of the control plane's log, its
environment, the CLI's output, `weft activity`, `weft servers list` or sshd's log. `rotate-key` took 0.37 s and left one
line of Weft's, a different one, with the user's own untouched. `revoke-key` took it off ("and the key is off the
server"), the list showed "no SSH key" under the server, and the agent stayed online: it dials out over HTTP. Rotating
then made a key and printed `ssh -p 2223 wefttest@127.0.0.1 "mkdir -p ~/.ssh && echo '...' >> ~/.ssh/authorized_keys"`;
run as the owner with their own key, it worked, and the next rotation signed in with it.

With sshd stopped, `rotate-key` exited 7 ("could not reach the server over SSH: 127.0.0.1:2223: Connection refused")
and changed nothing, the key still "held"; `revoke-key` exited 0, forgot the key ("revoked") and named the line to take
off by hand, which was then removed with `sed` as the user. A wrong password on a second server exited 6, "the server
refused the password for wefttest@127.0.0.1", with nothing added and the password in neither the answer nor the log;
nothing piped exited 3, "no SSH password: set WEFT_SSH_PASSWORD, or pipe it in (never on the command line)"; a password
after `--password` was refused as an argument, exit 2.

The same from the dashboard, signed in as octocat, at 1280 px: "Make a new key" (54 ms), its command run by hand,
"Rotate key" (0.8 s, a different line on the server), "Revoke" (0.2 s, no line of Weft's left), "Make a new key" again
and added; on the second server, "Use a password instead" and a wrong password: the field was empty the moment it was
sent, the row said "the server refused the password for wefttest@127.0.0.1", and the page held the password nowhere.
Nothing scrolled sideways at 390 px, and no page error was logged. The row first read "Reached over SSH with a key of
Weft's own" right after "Make a new key", before that key was on the server; it now reads "Weft holds an SSH key of its
own for it". `weft servers remove` then took Weft off over SSH with the key added by hand, `/etc/weft`'s self-host
files checked unchanged against their sums, and the throwaway user, its sudoers file and the sshd went. Removing first left
Weft's own line in `authorized_keys` (harmless, since Weft forgets the private half, but not Weft's to leave): removal
now takes it out, signing in with the key one last time (decision 0063). Run again, `weft servers remove` said "Removed
srv_kv5dtrvmwp3wxw48 and took Weft off it." and left the user's own line alone in `authorized_keys`. Last run 5
December 2026.

Weft gives the key up by itself (decision 0251), on `up.sh`'s stack, with a real sshd on 127.0.0.1:2223 for `wefttest` and
two servers' agents started by hand with their install scripts' keys, as plain processes:

```sh
weft servers connect 127.0.0.1 --port 2223 --user wefttest      # then its line into authorized_keys; again with --keep-key
weft servers install srv_q5fjy0mw29gr1ecs                       # exit 6, "systemd is not running": the key stays
weft servers install-script srv_q5fjy0mw29gr1ecs                # its agent started with the script's WEFT_AGENT_TOKEN
weft servers list; weft activity
```

18 s after the agent started, Weft's line was gone from `authorized_keys` and the user's own was still there; the list said
"no SSH key" with the server online, and the activity log had the SSH session and "weft: gave up its SSH key to srv_…". With
sshd stopped before a second server's agent called, its key went all the same, and the entry said "Connection refused" and
the line to remove. The dashboard's two sentences after an install and the box's description were looked at at 1280 and 375
px, the install's answer played: nothing scrolls sideways. Installs over SSH and by the script that work, installing again
and removing without a key are flow 208. A control plane stopped (`kill -TERM`) while it signed in to a server that took
the connection and never answered left after 4.8 s, `/healthz` still answering meanwhile, and its next start showed the
entry with "Weft was stopped before the server had answered" and the line to remove.
Last run 24 December 2026.

### 54. Moving apps off a server

A control plane on :4790 with data in memory, pointed at the Hetzner stand-in (`tools/e2e/cloud.mjs` on :4792), and two
servers played through the agent API with the agent token (read from a file, never printed): `srv_own`, which the team
connected itself (4096 MB, 127.0.0.1), and one Weft made in the stand-in (8192 MB, 127.0.0.2). Each called in every
15 s, carrying what it had reached in each move.

```sh
weft clouds connect hetzner --region fsn1 --max-servers 2; weft servers create hetzner   # the made server calls in
weft projects create shop --repo acme/shop; weft projects create blog --repo acme/blog
weft deploy shop; weft deploy blog              # both claimed and built by the made server, which has more room
weft domains add blog blog.example              # an apex: "A @ 127.0.0.2", so it reaches blog by that address
# past the autoscaler's five-minute cooldown, then:
weft domains remove blog blog.example
# each move: the target says staged, the leaving server stopped, the target running
```

With blog's apex domain on, the autoscaler left the made server alone six minutes after making it, though the pool
was at 8%. Nineteen seconds after the domain went, `weft activity` said "autoscaler: draining srv_… to remove it: its
apps move to the team's other servers, one at a time" ("apps set aside 1024 of 12288 MB on active servers (8%), below
30%") and "autoscaler: moving blog's production from srv_… to srv_own", and `weft servers list` showed it draining.
srv_own's routing table named blog arriving; once it said staged, the made server's named it leaving; once that said
stopped, srv_own's named it arrived, with 127.0.0.2 as a forwarder, and the made server's forwarding to 127.0.0.1.
The moment srv_own said running, the autoscaler booked shop's move, and shop went the same way: both ran on srv_own,
the made server forwarding all four of their names. Ten minutes after each switch (no names are published here, so
the window runs from the switch), the log said "autoscaler: moved blog's production from srv_… to srv_own (it runs
there, and the names point there)", then the same of shop, and 30 seconds later "autoscaler: destroyed srv_… in
hetzner (srv_… is draining and runs no apps)": the list showed it removed, srv_own running blog and shop, and the
stand-in held no servers. Last run 5 December 2026.

### 55. A production with an apex domain moved by hand

The control plane and the Hetzner stand-in as in flow 54, and the same two servers played through the agent API:
`srv_own` (4096 MB, 127.0.0.1) and one Weft made (8192 MB, 127.0.0.2). The autoscaler's scaling was `dry-run`
while blog was set up, so the made server stayed long enough to take its build.

```sh
weft clouds scaling hetzner dry-run; weft servers create hetzner      # the made server calls in
weft projects create blog --repo acme/blog; weft deploy blog          # claimed and built by the made server
weft domains add blog blog.example     # an apex: "A @ 127.0.0.2"
weft servers drain srv_…               # the made server
weft clouds scaling hetzner on
# the move: srv_own says staged, the made server stopped, srv_own running
weft servers destroy srv_…             # once the move was over and its window closed
```

The drain answered "Moving blog from srv_… to srv_own." and "point blog.example's A record at srv_own's address,
127.0.0.1", and `weft domains list blog` said `A @ 127.0.0.1` from then on, though blog still ran on the made server.
Once srv_own said running, its routing table had 127.0.0.2 as a forwarder, and the made server's forwarded
`blog.weft.localhost`, its preview name and `blog.example` to 127.0.0.1. When the window closed, ten minutes after the
switch, the activity log said "drain: moved blog's production from srv_… to srv_own". The made server's table then
kept `blog.example` alone (`{"part":"forwarding","to":"127.0.0.1"}`), and srv_own's kept 127.0.0.2 as a forwarder.
75 seconds later, with scaling on and the pool at 8%, the made server was still listed as draining, with no apps,
and the autoscaler had not destroyed it. `weft servers destroy` said "Destroyed srv_… in hetzner." then
"blog.example still pointed at srv_…: point its A record at 127.0.0.1". srv_own's table no longer named a forwarder,
and the stand-in held no servers. Last run 5 December 2026.

### 56. Moving apps between real servers, with requests flowing

Flows 54 and 55 played the servers through the agent API. Here both are real: a control plane on :4790 with data in
memory, pointed at the Hetzner stand-in on :4792, and two real agents, each with a real router on its own address and
the same port, as two machines would have: `srv_own` (4096 MB, `WEFT_PUBLIC_ADDRESS=127.0.0.1`, its router on
127.0.0.1:8091) and the server Weft made in the stand-in (8192 MB, 127.0.0.2, its router on 127.0.0.2:8091). Both
agents run as root, with systemd's umask (022), their data in `/tmp`, and the repositories of `tools/e2e/repos.sh` as
their `WEFT_GIT_BASE` (`file://`).

```sh
weft clouds connect hetzner --region fsn1 --max-servers 2; weft clouds scaling hetzner dry-run
weft servers create hetzner             # then its agent and router start, with the id it was given
weft projects create shop --repo acme/shop; weft projects create site --repo acme/site
weft projects create diag --repo acme/diag   # a static build that writes down what its build container saw
weft deploy shop; weft deploy site; weft deploy diag   # all three placed on the made server: the most room
weft domains add shop shop.example      # an apex: "A @ 127.0.0.2"
# a client asks the made server's router for shop.weft.localhost, shop.example and site.weft.localhost, every 50 ms
weft servers drain srv_…                # the made server
weft servers destroy srv_…              # once every move is over
```

The drain answered "Moving diag from srv_… to srv_own: srv_… is draining, and its other 2 apps move after it, one at
a time." diag's move reached "switched" and stopped there: a static site has no process, and the agent never said it
ran. With that fixed (`471fc36`) and srv_own's agent restarted, diag's move reached "started" at once, then site moved
(booked to started in 12 s), then shop (12 s). In each, srv_own's routing table named the app arriving, then arrived; the made
server's named it leaving, then forwarding to 127.0.0.1, shop.example included. `weft servers list` named every move
under both servers, and `weft domains list shop` said `A @ 127.0.0.1` from the moment shop's move was booked.
Afterwards the made server ran no container, and srv_own ran shop's.

Each move was over ten minutes after its switch, at the next half-minute step (diag at 07:00:00, site at 07:04:00, shop
at 07:04:30): "drain: moved shop's production from srv_… to srv_own" ("it runs there, and the names point there"). The
made server's table then kept `shop.example` alone, forwarding to 127.0.0.1, and `weft servers list` said under it
"forwards shop.example until its A record points at 127.0.0.1". The client sent 47,028 requests from 06:49:30 to
07:04:42. shop.example got 200 every time (16,012). shop.weft.localhost got 15,784 200s, then 404 from 07:04:30, and
site.weft.localhost got 15,232 200s, then 404 from 07:04:00: each name's first 404 came at the moment its move was
over. By then that name points at srv_own, and the made server's router no longer takes it. Through srv_own's router
both names answered 200, and shop.example through the made server's router still reached shop on srv_own.
`weft servers destroy` said "Destroyed srv_… in hetzner." and "shop.example still pointed at srv_…: point its A
record at 127.0.0.1". srv_own's table no longer named a forwarder, and the stand-in held no servers.

Then, with `644148f`: a fresh control plane, srv_own and srv_two (127.0.0.2) as real agents and routers, shop and site
on srv_two, shop.example on shop, and srv_two drained. The drain moved shop first and said
"point shop.example's A record at srv_own's address, 127.0.0.1". site.example was added to site before the drain
booked it. When it did, `weft activity` said "drain: moving site's production from srv_two to srv_own" and "srv_two is
draining; point site.example's A record at srv_own's address, 127.0.0.1". Before, only the drain's answer named a
record, so only for the first app.

Uptime checks said each production was down throughout: `weft.localhost` names do not resolve here, since no names
are published. Last run 5 December 2026.

### 57. Stopping a drain

A control plane on :4790 with data in memory and the dashboard, signing people in at the GitHub stand-in on :4701,
and two real agents, each with a real router on its own address: `srv_a` (1024 MB, 127.0.0.11) and `srv_b` (2048 MB,
127.0.0.12), with systemd's umask, their data in `/tmp`, and the repositories of `tools/e2e/repos.sh` as their
`WEFT_GIT_BASE` (`file://`).

```sh
weft members add octocat
weft projects create shop --repo acme/shop; weft projects create site --repo acme/site
weft deploy shop; weft deploy site     # srv_a alone is up: both are placed on it
# then srv_b's agent and router start
weft servers drain srv_a; weft servers undrain srv_a; weft servers undrain srv_a; weft servers undrain srv_9
weft servers drain srv_a               # then "Stop draining" on srv_a's row in the dashboard, as octocat
weft mcp                               # tools/list, then undrain_server on srv_b
```

The drain said "Moving shop from srv_a to srv_b: srv_a is draining, and its other app moves after it." The undrain,
straight after, said "srv_a takes apps again. shop still moves to srv_b, as it had begun to; nothing more moves off
srv_a."; the second "srv_a was not draining: it takes apps."; srv_9 got exit code 5 and "no server srv_9 in this
team". shop's move reached "started" (srv_a forwarding to srv_b), and both routers answered "shop v1". Over the next
three half-minute turns of the loop `weft servers list` showed srv_a online, still running site, and no move booked
for it. `weft activity` said "the operator's token: stopped draining srv_a" with "it takes apps again, and the apps
already moved stay moved; shop's production still moves to srv_b, as it had begun to".

The second drain booked site. In the dashboard srv_a's row said "draining", named both moves, and offered "Stop
draining" beside Remove, at desktop and phone widths. Pressing it showed "srv_a takes apps again. site still moves to
srv_b, as it had begun to; nothing more moves off srv_a." above the list, and the row turned "online". site's move went
on: within 20 s srv_b ran shop and site, srv_a held none, and both routers answered "site v1" (srv_a's by forwarding).
`weft activity` named octocat as the one who stopped the drain. `weft mcp` listed `drain_server` and
`undrain_server`, and `undrain_server` on srv_b answered `was_draining: false`. Last run 5 December 2026.

### 58. Membership read again on a refresh

A control plane on :4790 with data in memory, signing people in at a GitHub stand-in of its own on :4793
(`WEFT_E2E_ADMINS=monalisa:acme,octocat:acme`: GitHub says both are in acme), and srv_a's agent and router, the router
on 127.0.0.1:8091. The control plane and the router run under libfaketime (`apt-get install faketime`), with
`FAKETIME_TIMESTAMP_FILE` naming a file that holds the clock's offset and `FAKETIME_DONT_FAKE_MONOTONIC=1`, so an hour
passes by writing `+61m` to the file; the agent keeps the real clock.

```sh
weft projects create site --repo acme/site; weft access allow site org:acme; weft members add octocat
weft deploy site --branch feature/login   # a branch made in a copy of tools/e2e/repos.sh's acme/site
# in Chromium, as monalisa and as octocat in two contexts: open feature-login--site.preview.weft.localhost:8091
# the clock to +59m: both open it again; the stand-in restarted saying only octocat is in acme
# the clock to +61m: both open it again; /v1/me with each one's first session cookie, then octocat's new one
```

Both went through GitHub at first and saw "site v1"; each grant said acme and ran out 60 minutes after it was
signed. At 59 minutes both opened the preview again without going through GitHub, and so did monalisa once GitHub no
longer listed monalisa in acme: nothing tells Weft, and the grant still held. At 61 minutes octocat's first session still
answered `/v1/me` with 200 (it lasts 12 hours for the dashboard and API). Then both browsers went through GitHub on
their next page load (the stand-in asks for the login each time, where GitHub returns at once for an app already
authorised): monalisa got "Not allowed: monalisa is not allowed to open this preview", and octocat saw "site v1"
with a new grant, again for 60 minutes. Their first sessions then answered 401, and octocat's new one 200. At 62
minutes octocat opened the preview without GitHub. `weft logs site` had "refused monalisa (GitHub) ... as they
signed in: the project's policy keeps them out". Last run 5 December 2026.

### 59. The server limit, what it costs, and raising it

A control plane on :4790 with data in Postgres (a throwaway server, migrations run to 43), the cloud stand-in
(`tools/e2e/cloud.mjs`) on :4792 answering for Hetzner with its price list, a GitHub stand-in on :4793 for octocat's
sign-in, and srv_own, whose calls to the control plane were made by hand as its agent makes them (curl, the agent
token read from a file), claiming with 600 MB and given a production of 512 MB.

```sh
weft clouds connect hetzner --region fsn1 --max-servers 2   # HCLOUD_TOKEN from a file, never on the command line
# srv_own claims with 600 MB and is given a production of 512: the autoscaler adds a server on its next look
weft clouds list; weft servers create hetzner; weft clouds list; weft servers create hetzner
weft clouds limit hetzner 1; weft clouds limit hetzner 0; weft clouds limit hetzner 4; weft clouds list --json
weft mcp   # tools/call set_cloud_limit with 1, then 3
weft clouds connect hetzner --region fsn1 --max-servers 1
# in Chromium as octocat: the Servers page at 1280 and 390 wide, then "Raise to 5"
```

Connecting said "Connected hetzner in fsn1: Weft may run up to 2 servers there, about €9.02 a month at most: €4.51
each." The autoscaler added a server ("apps set aside 512 of 600 MB on active servers (85%), above 80%") and wrote,
once, "added srv_… in hetzner, near its limit: 1 of 2 servers, so one more and Weft adds no more; raise it with `weft
clouds limit hetzner 4`". The list then said hetzner was near its limit with the same command, and after a second
server "hetzner is at its limit of 2: Weft adds no servers, and apps keep serving on what exists". A third create
exited 6. `weft clouds limit hetzner 1` exited 6 with "hetzner runs 2 of Weft's servers: set at least 2, or remove
servers first", and 0 exited 3; 4 said "hetzner may now run up to 4 servers, about €18.04 a month at most: €4.51 each."
and the JSON had `price_cents` 451, `EUR`, `headroom` room and `raise_to` 6. Through MCP, 1 was refused as a conflict
and 3 was set (near, €13.53); connecting again with `--max-servers 1` exited 6. Postgres held `hetzner|3|451|EUR`. On
the Servers page the account read "2 of at most 3 servers running · up to €13.53 a month" with "Near its limit: one
more server and Weft adds no more." and the button "Raise to 5 · up to €22.55 a month", with no sideways scroll at
phone width; the click said "hetzner may now run up to 5 servers, about €22.55 a month at most: €4.51 each." and the
row became "2 of at most 5 servers running · up to €22.55 a month". The activity log had each change of the limit, by
the operator's token (CLI and MCP) and by octocat (the page), and none of the refused ones. Last run 5 December 2026.

### 60. An app's port taken by another program

A control plane on :4790 (data in memory), an agent srv_p running apps in containers (as root, runc installed) with
its data in `/tmp/wp`, its router on :8090, and two repositories served from files: acme/shop, and acme/slow, a Node
server that listens on its `PORT` only eight seconds after it starts. Beside them, a stranger: a script that watches
the agent's cgroups for a new web container, reads `PORT` from its processes' environment, listens on that port
first, and writes down each connection it takes.

```sh
weft projects create shop --repo acme/shop; weft deploy shop   # then the router with Host: shop.weft.localhost
weft projects create slow --repo acme/slow; weft deploy slow   # the stranger takes its port before it listens
curl -H 'Host: slow.weft.localhost' http://127.0.0.1:8090/     # five times
```

Shop was built and served in its container ("shop v1 greeting=undefined path=/"), its node process among the pids in
its cgroup's `cgroup.procs` and holding the socket on its port, so the agent took it for the app's own. For slow, the
stranger took port 21640 and was connected to once; the agent said `another program listens on an app's port: starting it
on another project="prj_…" revision="rev_…" process="web" port=21640`, and all five requests through the router were
answered "slow on port 11562", by the app, none by the stranger. Before this change the agent took any answer on the
port for the app's, and the router would have sent slow's requests to the stranger. Last run 5 December 2026.

### 61. An offline server is told once, and its apps keep serving

Two control planes on one Postgres (a fresh database on a throwaway server, migrations run to 44), on :4790 (with the
dashboard) and :4791, a GitHub stand-in on :4793 for octocat's sign-in, an agent srv_p running apps in containers
with its data in `/tmp/wo` and calling :4790, and its router on :8090; acme/shop served from a file.

```sh
weft members add octocat; weft projects create shop --repo acme/shop; weft deploy shop
kill -STOP <the agent's pid>          # it calls no more; its app and router run on
weft activity; weft servers list; curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8090/; weft deploy shop
# in Chromium as octocat: the Servers page at 1280 and 390 wide
kill -CONT <the agent's pid>; weft activity; weft deployments list shop
```

Shop was built and served ("shop v1 greeting=undefined path=/", 200). 73 s after the agent stopped, the activity log
had, by weft, "srv_p went offline: its apps keep serving as they were, and deploys to it wait until it is back" with
"its agent has not called for 1 minute"; `weft servers list` said offline, last seen 1m ago, still holding shop; the
router still answered 200; Postgres held the agent's last call as `offline_since`. A deploy made then stayed building.
The Servers page showed srv_p offline, "last called 2 minutes ago", and under it "Its apps keep serving as they were;
deploys to it wait until it is back.", then its memory, shop, and Drain and Remove, with nothing scrolling sideways at
phone width. 20 s after the agent went on, the log had "srv_p is back online after 2 minutes" ("its agent is calling
again"), `offline_since` was empty, and the waiting deploy built and became production. After two more looks each
entry was there once: both were written by the plane on :4790, the one on :4791 wrote none. The log also had "shop's
production is down", from the uptime check: this stack did not set `WEFT_UPTIME_VIA` (as `tools/e2e/up.sh` does), so
the check looked up shop.weft.localhost, which does not resolve here. Last run 5 December 2026.

### 62. A Next.js app

An in-memory control plane on :4790, an agent srv_nx running apps in containers with its data in `/tmp/wn`, and its
router on :8090. acme/shop is a Next.js 15.5 app made with `npm install next react react-dom` and nothing else: no
`vercel.json`, no Procfile. It has a home page with a `next/image`, an `/isr` page with `export const revalidate = 5`,
and a route handler at `/api/hello`; `package-lock.json` is committed and `node_modules` is not.

```sh
weft projects create shop --repo acme/shop; weft deploy shop; weft deployments logs shop <its id>
r(){ curl -s -H "Host: shop.weft.localhost" "http://127.0.0.1:8090$1" "${@:2}"; }
r /; r /api/hello; r /isr; sleep 7; r /isr; sleep 2; r /isr
r '/_next/image?url=%2Fphoto.png&w=64&q=75' -H 'Accept: image/webp' -D -    # twice
weft projects update shop --freeze-production 1    # then wait, then r /isr
```

The build ran `npm install` and `next build` in its container and listed `/` and `/isr` as static (`/isr` revalidating
every 5 s) and `/api/hello` as dynamic; its container started 25 s after the deploy was made. Through the router, `/` was the page ("Next.js on
Weft", with `/_next/image` URLs in its `srcset`), `/_next/static/chunks/*.js` answered 200, and `/api/hello` answered
`{"hello":"world","from":"/api/hello"}`. `/isr` first said it was rendered at 12:04:48, the build's own render; the
requests 7 s and 9 s after it said 12:05:15 and 12:05:22: Next.js rendered the page again in its container and kept
it in the revision's `.next`, which the container may change.
`/_next/image` answered `image/webp`, 252 bytes, `x-nextjs-cache: MISS`, then `HIT`, from
`.next/cache/images` in the revision's folder. With production set to freeze after a minute, its container stopped
(CRIU cannot run here: "the agent lacks CAP_SYS_RESOURCE"), and the next request to `/isr` woke it in 0.86 s, a 200
with its page; `/api/hello` and `/` then answered in 51 and 6 ms. The build folder was 541 MB, 491 MB of it
`node_modules` and 48 MB Next.js's webpack cache. Last run 5 December 2026.

### 66. The build cache

The stack and app of flow 62, built again from this tree: an in-memory control plane on :4790, srv_nx's agent running
builds and apps in containers with its data in `/tmp/wn`, its router on :8090, and acme/shop, the Next.js 15.5 app with
no deploy config. A second commit changed the home page's heading.

```sh
weft projects create shop --repo acme/shop; weft deploy shop      # then push a commit and deploy again
weft deploy shop --branch feature
weft env set shop VERCEL_FORCE_NO_BUILD_CACHE 1 --environment production; weft deploy shop
du -sh /tmp/wn/cache/<project>/*/*
```

The first build's log began "started from nothing: no build of this project has kept anything yet"; `npm install` took
8 s. Afterwards `/tmp/wn/cache/<project>/production/home`, `nobody`'s, held npm's `~/.npm` (168 MB) and `kept/.next/cache`
Next.js's webpack and SWC caches (48 MB). The second build, of the new commit, said "started from what production's last
build kept on this server" and "put .next/cache back as the last build kept it"; `npm install` took 6 s, and the router
then served the new heading. A preview of `feature` said "started from what production's last build kept on this server,
as previews have kept nothing yet", and left `previews/` beside `production/`. With `VERCEL_FORCE_NO_BUILD_CACHE=1` set
for production, the next build said "started from nothing, as VERCEL_FORCE_NO_BUILD_CACHE says", installed in 8 s, and
production's `kept` went back from 54 MB to that build's 48 MB.

Then with a bucket: the stack started afresh with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, a bucket `acme-weft` in moto
(flow 24) connected with `weft storage connect`, and the same project made again. The first build started from nothing
(`npm install` 9 s); a second after the build was kept in the bucket, `weft logs shop` said "kept what this build keeps
for the next one in the team's bucket", and the bucket held `weft/cache/<project>/production.tar.gz`, 162.5 MB, beside
the build's own 194.6 MB. With `/tmp/wn/cache` removed, the next deploy's build said "started from what production's
last build kept in the team's bucket" 2 s after the deploy was made, put `.next/cache` back, and installed in 6 s. With
it removed again, a preview of `feature` said "started from what production's last build kept in the team's bucket, as
previews have kept nothing yet", and the bucket then held `previews.tar.gz` too. No packed file was left in the cache
folder. Last run 5 December 2026.

### 67. What's running

The stack of flow 66, built again from this tree, with its data in `/tmp/wn` started empty, and acme/jobsy: a Python
web process, a worker `emails` that waits, and a cron, all in its `platform.json`; a branch `broken` whose
`platform.json` gives `processes.web` a number.

```sh
weft projects create jobsy --repo acme/jobsy; weft deploy jobsy
weft deployments list jobsy; weft --json deployments list jobsy
weft deploy jobsy --branch broken; weft deployments list jobsy
weft mcp     # initialize, then tools/call list_deployments {"name":"jobsy"}
```

The ready build listed three lines under it: "runs: a web process, `python3 server.py`", "runs: the worker emails,
`python3 emails.py`" and "runs: a cron calling /api/nightly at 0 3 * * *"; `--json` gave the same as `running`
(`site` of kind `server` with its command, one worker, one cron). The router answered at `jobsy.weft.localhost` and
`ps` showed `python3 server.py` and `python3 emails.py`, one each. The broken branch's build failed with
"platform.json: `processes.web` must be a string" and listed no `runs:` line, and its JSON had no `running`. The MCP
tool `list_deployments` gave the ready deployment's `running` and none for the failed one.

Then the dashboard: the control plane started again with the dashboard built (`WEFT_DASHBOARD_DIR`) and signing in
through the GitHub stand-in, octocat added with `weft members add`, jobsy made and deployed again, and a job queued
with `weft jobs enqueue jobsy --path /api/send`. Signed in as octocat, production's row on the project page said
"Runs a web process, 1 worker, 1 cron job and background jobs"; opened, it listed the web process and the worker with
their commands, the cron with its path and schedule, and "Background jobs the app queues, to `/api/send`" with a link
to the Jobs tab. At a phone's width the schedule first broke across two lines inside its code; it is held on one line
now, and both widths were looked at again. Last run 5 December 2026.

### 68. Advanced, closed until it is wanted

The dashboard stack of flow 67, with the dashboard built from this tree, and acme/shop, whose `main` and `feature`
branches are a Next.js app. Signed in as octocat, New project asked for a Name and a GitHub repository and nothing
else; under them, closed, "Advanced: the repository's default branch deploys to production, built from its root",
and the Production branch field could not be seen. Opened, it showed Root directory and Production branch, side by
side at 1280 px and one under the other at 390 px. The project `shopfront` made from acme/shop with `feature` typed
as its production branch went to its page at once, and its first build was ready on `feature`, marked Production:

```sh
weft --json projects list     # shopfront: repo acme/shop, production_branch feature
weft deployments list shopfront   # one ready revision on feature, production, "runs: Next.js's server"
curl -H 'Host: shopfront.weft.localhost' http://127.0.0.1:8090/   # the app's page
```

Deploy a branch then asked for the Branch alone, with "Advanced: the branch's latest commit" holding Commit. At a
phone's width its Deploy button first came above Commit; it comes after it now, in the page's order as well as on
screen. Each other form was opened at 390 px and looked at: connecting a server keeps User and Port under "as root,
on SSH's port 22", a bucket its Prefix under "Weft keeps everything under `weft/` in the bucket", a cloud account its
limit under "Weft runs at most 3 servers there", an agent's token its Days under "it stops in 30 days", and an import
from Vercel its team and Weft name. A share link's Days, under "it lasts 7 days", is held by its browser scenario.
Last run 5 December 2026.

### 69. Diagnose a server

The stack of flow 68, its control plane started again from this tree (in memory, so octocat added again), and
`jobsy` made from acme/jobsy and deployed until its revision was ready on srv_nx. Then:

```sh
weft servers diagnose srv_nx    # "srv_nx: online", "Its agent runs 0.0.0, and last called 19s ago.",
                                # "Takes prod, preview and build.", "512 of 4096 MB set aside for its apps.",
                                # "Runs jobsy (512 MB).", "Builds are kept on each server's own disk: ...",
                                # and the line that saves it for support with --json
weft servers label srv_nx prod,preview,build
weft servers diagnose srv_nx    # now "Recent activity that names it": the label, by the operator's token
weft --json servers diagnose srv_nx > srv_nx.json   # no add_key; neither the operator's token, the agent's,
                                # nor the control plane's key in it (each searched for by its value)
weft servers diagnose srv_nope  # "no server srv_nope in this team", exit code 5
```

`weft mcp`, initialised and asked for its tools, listed `diagnose_server` with one input, `id`; called for srv_nx it
answered the same bundle, jobsy on it.

Then the dashboard, built from this tree and served by that control plane, signed in as octocat through the GitHub
stand-in, at 1280 and 390 px: srv_nx's row on the Servers page had Diagnose beside Drain and Remove, in their style.
Pressed, the browser saved `weft-srv_nx-2026-12-05.json` (the same bundle, jobsy and the label in it, no `add_key`,
and none of the three secrets, searched for by value), and a line under the row's buttons said "Saved
weft-srv_nx-2026-12-05.json. Send it to support: nothing in it is secret." Nothing scrolled sideways on the phone.
The first look had the button as a bordered one, larger than Drain and Remove, and stretched by what it said: it is
drawn as they are now, and what it says has a line of its own. Last run 5 December 2026.

### 70. Writes to local disk

The stack of flow 69 started again from this tree: a control plane in memory on :4790, srv_nx's agent running apps in
runc containers with its data in `/tmp/wn`, and its router on :8090. `acme/notes` is a bare repository the agent reads:
a Procfile and a Python server that opens `db.sqlite3` beside itself as it starts, and appends to
`data/guestbook/entries.txt` on each `GET /sign`.

```sh
weft projects create notes --repo acme/notes && weft deploy notes
weft deployments list notes        # "writes to its server's disk: 1 file, 8 KiB, in db.sqlite3", then where such
                                   # files belong: "a database or the team's bucket (`weft blobs`)"
curl -H 'Host: notes.weft.localhost' http://127.0.0.1:8090/sign   # three times
weft deployments list notes        # 56 s later: "2 files, 9 KiB, in data/guestbook/ and db.sqlite3"
weft --json deployments list notes # "disk_writes": {"files": 2, "bytes": 8213, "places": [...]}
weft projects create jobsy --repo acme/jobsy && weft deploy jobsy   # writes nothing: no line, no disk_writes
```

`weft mcp`'s `list_deployments`, called for notes, answered the same `disk_writes`. `find -newer` the build's
`<revision>.deploy.json` listed the same two files the agent counted, and nothing in jobsy's folder. The first deploy
failed: the app could not open its database ("unable to open database file"). A build no command ran in stayed root's,
and the app runs as `nobody`, so its own folder was read-only to it, against decision 0047; the runtime now hands such
a build to `nobody` before the app starts, and the deploy after it was ready, its folder `nobody`'s.

In the dashboard (`weft members add octocat`, then signed in through the GitHub stand-in), notes' Deployments tab
warned on its row, under what it runs: "Writes to its server's disk: 2 files, 8.0 KB, in data/guestbook/ and
db.sqlite3.", then what is lost and where such files belong. jobsy's row said nothing of its disk. The servers page's
Storage section, with no bucket, said apps have nowhere but their server's disk to keep files. Looked at at 1280 and
390 px; nothing scrolled sideways. Last run 5 December 2026.

### 63. An app's port is closed to everyone but its server

This tree's agent and router built as a static release with `WEFT_VERSION=0.3.0`, packed as the Release workflow packs
them with their `SHA256SUMS` in `/srv/releases/v0.3.0`, and a control plane in memory on :4790 that hands servers that
release (`WEFT_RELEASES_URL=file:///srv/releases`). `tools/e2e/systemctl` stands in for systemd, as in flow 41; it
now runs a `Type=oneshot` unit to its end and starts a unit's `Requires` first. The app is a Node server that calls
`listen(PORT)` with no address, as most do, from a bare repository the agent reads (`WEFT_GIT_BASE=file://...`).

```sh
weft --json servers connect 127.0.0.1                               # srv_2han31bha3dh88rv
weft servers install-script srv_2han31bha3dh88rv | PATH=$STAND_IN:$PATH bash
nft list table inet weft
weft projects create web --repo acme/web && weft deploy web
curl -H 'Host: web.weft.localhost' http://192.0.2.2/hi               # the router, at the server's own address
curl -m 3 http://192.0.2.2:26741/hi                                  # the app, around the router
curl http://127.0.0.1:26741/hi                                       # the app, as the router asks it
nft delete table inet weft; curl -m 3 http://192.0.2.2:26741/hi      # the rules taken off by hand
systemctl restart weft-firewall; curl -m 3 http://192.0.2.2:26741/hi
weft servers install-script srv_2han31bha3dh88rv | PATH=$STAND_IN:$PATH bash
PATH=$STAND_IN:$PATH weft-uninstall
```

The install took 7 s. It wrote `/etc/weft/firewall.nft` and `weft-firewall.service` (oneshot, before
`network-pre.target`, after `nftables.service`), and the agent's unit has `Requires=weft-firewall.service`; all three
were active, and `nft list table inet weft` showed the chain: replies let through, then TCP to 20000-29999 dropped
unless sent to `127.0.0.0/8` or `::1`. The first deploy failed: git refused the root-owned test repository as the
`weft` user ("dubious ownership"), which only the test's own repository could cause; owned by `weft`, the next deploy
was ready, and `ss` showed `node` on `0.0.0.0:26741`. The router answered at the server's own address (192.0.2.2:80),
200 "Hello from web at /hi"; the app asked there directly timed out (curl exit 28); asked at `127.0.0.1:26741` it
answered 200. With the table deleted by hand, the app answered at 192.0.2.2:26741: the hole the rules close. After
`systemctl restart weft-firewall` it timed out again, and the router still answered. Installed again, `nft list ruleset`
held one `inet weft` table with its two drops, and the app (the same process) kept serving through the router.
`weft-uninstall` said "Weft is off this server", and left no `inet weft` table, no `weft-firewall` unit or
`firewall.nft`, no `weft` user and no app; `/etc/weft`'s self-host files checked unchanged against their sums. Last run
5 December 2026.

### 71. A one-off command

The stack of flow 62 rebuilt from this tree: a control plane in memory on :4790, agent srv_nx (root, so builds and
apps run in runc containers) with its data in `/tmp/wn`, its router on :8090, and `acme/notes` (a Procfile and a
Python server) from a bare repository the agent reads (`WEFT_GIT_BASE=file://...`).

```sh
weft projects create notes --repo acme/notes
weft env set notes DATABASE_URL postgres://db.internal/notes && weft env set notes STRIPE_KEY sk_live_...
weft deploy notes
weft run notes 'printenv DATABASE_URL >/dev/null && echo migrated 3 tables; ls; id -un; echo key=$STRIPE_KEY port=${PORT:-none}; pwd'
weft run notes 'ls -a /tmp/wn /tmp/wn/runs; ls /tmp/wn/builds; touch /usr/x; echo $HOME'
weft run notes 'echo nothing to migrate; exit 3'; echo $?
weft run notes 'rm server.py Procfile' && weft run notes 'ls server.py'
curl -H 'Host: notes.weft.localhost' http://127.0.0.1:8090/
weft logs notes
weft --json run notes 'echo seeded'
weft run notes 'sleep 2; echo later' --detach && weft runs get notes <id>
weft mcp                                     # run_command, then get_run until it ends
WEFT_TOKEN=<a token made with --project notes> weft run notes ls
weft run notes 'sleep 45' --detach; kill -STOP <agent>; weft runs get notes <id>; kill -CONT <agent>
```

The first run answered in 0.5 s: "migrated 3 tables" (its variable was there), the build's `Procfile`, `db.sqlite3` and
`server.py`, `nobody`, `key=[redacted] port=none`, and `/tmp/wn/runs/<id>`, a copy of the build mounted at its own path.
In it `/tmp/wn` held only `runs`, and `runs` only its own copy: no `builds`, no identity key, no other run;
`/usr` was read-only and `HOME` was `/tmp`. `exit 3` came back to the shell as 3, after "nothing to migrate". A run
that removed `server.py` and `Procfile` succeeded, the next run still found `server.py`, and the router still
answered "notes: ok": each run has a copy of its own. `/tmp/wn/runs` was empty after every run (the copy and its log
removed once sent). `weft logs notes` showed each run's lines as `run:<id>` beside the deployment's. `--json` printed
the run (`succeeded`, exit code 0, srv_nx, production) and its two lines; `--detach` said the run's id and how to read
it, and `weft runs get` read "running", then "succeeded" with "later". Through `weft mcp`, `run_command` queued a run
of `echo from an agent; exit 4` and `get_run` read it "failed", exit code 4, "the command exited with code 4", with its
lines. A token for notes' previews was refused with exit 4 ("this token reaches the previews of notes only"). With the
agent paused by SIGSTOP while `sleep 45` ran, `weft runs get` read "running" until 31 s later, when it read "failed: the
server stopped responding on every attempt": read once its lease had run out, with no other server to claim work
(found by the scenario, fixed before this run). Resumed, the agent logged the run as not reported (its lease lost),
the run stayed failed, and the next run succeeded.

Then against `acme/box` (flow 64's app: `node:22-alpine`, `WORKDIR /app`, built by the same agent with buildah), with
`GREETING`, `DATABASE_URL` and `API_SECRET` set:

```sh
weft run box 'pwd; ls; cat built.txt; id; head -1 /etc/os-release; node --version; echo db=$DATABASE_URL port=${PORT:-none} home=$HOME; echo $PATH'
weft run box 'touch /app/x /x; rm server.js; ls /; ls /tmp/wn; ls /etc/weft'
weft run box 'ls server.js /x; wget -qO- --header "Host: box.weft.localhost" http://127.0.0.1:8090/; node -e "process.exit(5)"'; echo $?
weft --json run box 'echo seeded from the image'
weft mcp                                     # run_command and get_run on box: exit 4
```

The first answered in 1.0 s, in `/app` with the image's files (`Dockerfile`, `built.txt`, `server.js`), as `nobody`, on
the image's Alpine with its node (v22.23.5), the variables redacted (`built with GREETING=[redacted]` too), no `PORT`,
`HOME` `/tmp` and the image's `PATH`. The second changed its copy freely (`/x` made, `server.js` removed) and its `/`
was the image's (`app bin dev etc ... x`): no `/tmp/wn`, no `/etc/weft`. The third found `server.js` back and no
`/x`, reached the app through the router (the server's network, the server's `resolv.conf`), and its exit code 5 came
back to the shell; the app went on answering. `--json` read `succeeded`, exit code 0; MCP's `get_run` read `failed`,
exit code 4, its line naming Alpine. A run against notes still saw its build as `nobody`. `/tmp/wn/runs` was empty
after each. The stack's data folder, made under `umask 077`, first kept box from starting ("/tmp/wn is closed to the
app's user"), as flow 64 found; `chmod o+x /tmp/wn` let it through. An image with no `/bin/sh` fails its run saying so
(the agent's tests and `runs.feature`). Last run 5 December 2026.

### 72. A pull request's smoke test and screenshot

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

### 73. The whole log

The stack of flow 1 (`tools/e2e/up.sh`) on this tree. `acme/chatter`'s build prints `first-line of the build`, 7,000
`filler` lines and `last-line of the build`; its server prints `connecting to $DATABASE_URL` and each request.

```sh
$W projects create chatter --repo acme/chatter
echo "postgres://admin:<a password>@db/chatter" | $W env set chatter DATABASE_URL
$W deploy chatter && ready chatter && r chatter.weft.localhost /hello
$W deployments logs chatter <id> | wc -l; $W logs chatter --lines 1000 | grep -c first-line
WEFT_LINKS_VIA=http://127.0.0.1:8080 $W logs chatter --whole | wc -l
$W --json logs chatter --whole
curl -H 'Host: chatter.weft.localhost' 'http://127.0.0.1:8080/.weft/logs?grant=<the link's>'   # GET, HEAD, POST, then changed
weft mcp                                     # get_whole_log for chatter, then for a project that does not exist
$W logs chatter --whole                      # no WEFT_LINKS_VIA: chatter.weft.localhost resolves to nothing here
$W projects create quiet --repo acme/chatter && $W logs quiet --whole
```

The build log the control plane keeps had its 2,000 newest lines, ending `filler 5003` and lacking the first; the
stream's newest 1,000 lacked it too. The whole log, read in 0.02 s, had all 7,019 lines oldest first, from `build
started from nothing` and `first-line of the build` through `filler 7000`, `last-line of the build`, `connecting to
[redacted]` and `GET /hello`, with no line holding the password. `--json` printed one link, srv_a's, at
`https://chatter.weft.localhost/.weft/logs?grant=…`, good for five minutes. Through the router the link answered 200
`text/plain` (300 KB) with `no-store`, `nosniff`, `content-security-policy: sandbox`, `no-referrer` and `noindex`;
HEAD 200 with no body; POST 405; a grant with one character changed, no grant, or the link asked on shop's host, 404
"No such log here."; and the same link five minutes on, 404. MCP's `get_whole_log` gave the same kind of link, and an
error for a project that does not exist. Without `WEFT_LINKS_VIA` the CLI said `srv_a: ...` (the proxy refused the
name), "the whole log lacks the lines of the servers above" and exited 7, never printing the link; for a project no
server runs, "no server routes an app of quiet, so none keeps a whole log of it", exit 5, and `--json` an empty list.
In the dashboard at 1280 and 390 px, signed in as octocat, chatter's Logs tab had a "Whole log" button beside
"Following new lines"; it became "Open the whole log" (a new tab, no opener, no referrer), and that address, asked
through the router, showed 7,023 lines starting with the build's first, with nothing sideways and no console errors.
Last run 5 December 2026.

### 74. Edge mode

The Hetzner stand-in (`tools/e2e/cloud.mjs`, with its floating IPs), a control plane in memory on :4790 built from
this tree, and two servers made in the stand-in with `weft servers create hetzner`. Each server ran this tree's real
agent and router as root: A on 127.0.0.2 and B on 127.0.0.3, each router on ports 8091 and 8443.
`/usr/local/lib/weft/edge-addresses` was a stand-in that does nothing, so the agents reported themselves ready to hold
the address without adding it to this machine's interface. `acme/site` was deployed and placed on B. B's router held
a certificate for `site.weft.localhost` from a throwaway CA, since its ACME directory pointed nowhere. On loopback, a
connection from this machine to 127.0.0.3 leaves from 127.0.0.1, so B could not tell A's connections from anyone
else's. For the run, `ip route add local 127.0.0.3/32 dev lo src 127.0.0.2 table local` made A's leave from A's own
address; it was removed afterwards.

```sh
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 4
$W servers create hetzner                   # twice: A and B, each agent started with its id
$W projects create site --repo acme/site && $W deploy site
$W firewall block site 127.0.0.4
$W edge enable --cloud hetzner && $W edge
curl --resolve site.weft.localhost:8443:127.0.0.2 --cacert ca.pem https://site.weft.localhost:8443/
curl --interface 127.0.0.4 --resolve site.weft.localhost:8443:127.0.0.2 --cacert ca.pem https://site.weft.localhost:8443/
curl -H 'Host: site.weft.localhost' http://127.0.0.2:8091/
python3 proxied.py 127.0.0.5 8443 ca.pem    # a PROXY header naming 198.51.100.7, then TLS, straight to B
python3 proxied.py 127.0.0.2 8443 ca.pem
```

`weft edge` said "Every app answers at 95.217.0.53 (hetzner), held by" A, "with" B "standing by". Each agent wrote the
address to `edge/addresses` in its data folder. A's routing table carried the address and passes for
`site.weft.localhost` and `main--site.preview.weft.localhost` to 127.0.0.3. B's carried the address alone, and each
server believed the other as a forwarder.

- Through A, HTTPS for site answered 200 "site v1" with site's own certificate, which openssl checked against the
  throwaway CA. A holds no certificate for site, so the connection was passed on whole.
- From 127.0.0.4, the address site's firewall blocks, B refused it with 403, reading the visitor from A's PROXY
  header.
- Port 80 through A was sent on to B. B answered 308 to HTTPS, as it does for anyone: plain HTTP goes to HTTPS
  before anything else, the firewall included (decision 0018).
- A PROXY header sent to B from 127.0.0.5 was closed at once. The same header from 127.0.0.2 was believed, and B
  answered 200.

Then a second control plane on :4793 from this tree. It served the dashboard built from this tree, signed people in
through the GitHub stand-in and made servers in the same Hetzner stand-in.

- Signed in as octocat, the Servers page had an "Edge address" section under the cloud accounts. It said each app
  answers at its own server's address, and what edge mode would give, with "Turn on in Hetzner".
- With two servers made there that had not called in, turning it on was refused with "edge mode needs two of your
  servers in hetzner that are online and take production: 0 are".
- Both servers then called in as agents ready for the address (played by hand). Turning it on from the page gave
  95.217.0.59, held by the 4096 MB server with the 2048 MB server standing by. The address and the ids were drawn as
  code, and a notice said to point each custom domain's A record there.
- Turn off asked for the address to be typed. Once it was, the section said when the address goes back to Hetzner,
  and the next pass gave it back.
- `weft clouds disconnect hetzner`, and the dashboard's Disconnect, were refused while edge mode was on, saying to
  turn it off with `weft edge disable` first. After turning it off, both were refused again, naming when the address
  goes back. After that time disconnect was refused only for the two servers, and once they were destroyed it
  disconnected.

The section off, on and turned off, and both refusals to disconnect, were looked at at 1280 and 390 px, the on state
in dark as well; nothing scrolled sideways. Last run 6 December 2026.

Three servers, with agents cut off from the control plane or whole servers gone: flow 200.

### 75. The hosted plan

The stack with Stripe's stand-in (`tools/e2e/stripe.mjs`): `WEFT_E2E_STRIPE=1 tools/e2e/up.sh`. It makes a webhook
secret in `$WEFT_E2E/stripe-webhook-secret`, starts the stand-in on :4706 sending its events to the control plane,
and starts the control plane with Stripe's settings, which logs "teams are billed through Stripe at
price_weft_plan". The dashboard was built from this tree.

```sh
$W members add hubot
$W billing                                  # no plan yet: free until your first app is live
$W projects create site --repo acme/site && $W deploy site && ready site
$W billing                                  # no plan yet: your first app is live, so new deploys wait for a card
$W deploy site --branch feature-x           # exit 8, naming `weft billing checkout`
```

Then the dashboard at `http://127.0.0.1:4700/`, signed in as hubot:

- The Team page's tabs were Members, Tokens, Activity and Plan. On a control plane given no Stripe settings there is
  no Plan tab.
- The Plan tab said "No plan yet: your first app is live, so new deploys wait for a card" with the price: "$5 a month
  with 2 servers, $3 for each after, prorated by Stripe."
- Deploying feature-x from site's page was refused with "Your first app is live. Add a card to keep deploying: $5 a
  month with 2 servers. Add a card", the last three words a link to the Plan tab.
- "Add a card" opened the stand-in's checkout. Paying came back to the Plan tab, which asked for the plan at once
  rather than wait for Stripe's webhook, and said "On: 1 server, $5.00 a month", "1 server connected · renews" a
  month on, and "Manage at Stripe". `$W deploy site --branch feature-x` then built.
- In the stand-in's portal, "Make the card fail" left "On, but the last payment failed: Stripe is trying again" with
  Manage at Stripe as the main button. "Cancel plan" left "Lapsed: new deploys and servers wait for a card". A deploy
  from the CLI was refused, saying so, and production still served "site v1".
- The Activity tab had Stripe's "plan on", "the last payment failed" and "plan lapsed", each once.
- Paying again from the lapsed plan put it back on.

Every screen was looked at at 1280 and 390 px, in light and dark; nothing scrolled sideways. The only failed
responses were the 401 of `/v1/me` before signing in and the 402 of the refused deploy. Last run 6 December 2026.

Stripe's webhook while the team's plan is being changed: the billing lock held from `psql`
(`SELECT pg_advisory_lock(hashtextextended('billing:<team>', 0))`), and the plan cancelled at the stand-in
(`curl -d status=canceled 127.0.0.1:4706/_stand-in/subscriptions/<id>`). The stand-in's log had its `200` at once and
`stripe_events` the event, not handled. The control plane's log said "was not handled and is tried again" with
`seconds=5 error=the team's plan is being changed`, and the plan lapsed within ten seconds of the lock being let go.
The control plane killed
(`kill -9`) with the event in hand and started again: handled once the three minutes it was taken for were over. An event
sent by hand twice was kept once, one signed with another secret got `400`, and one sent while the stand-in was stopped
(`kill -STOP`) was answered in 5 ms and handled once it went on. The activity log had each change once. Last run 23
December 2026.

What the control plane finds at Stripe's webhook endpoint as it starts, in `$WEFT_E2E/cp.log`. The stand-in begins with one
that sends everything: "sends every event Weft acts on". Each change below, then the control plane started again:

```sh
S=127.0.0.1:4706/_stand-in/webhook_endpoints; U=http://127.0.0.1:4700/v1/webhooks/stripe
curl -d "[{\"url\": \"$U\", \"status\": \"disabled\"}]" $S     # "is disabled, so Stripe tells Weft nothing: enable it ..."
curl -d "[{\"url\": \"$U\", \"enabled_events\": [\"checkout.session.completed\", \"customer.subscription.created\",
  \"customer.subscription.updated\", \"customer.subscription.deleted\", \"charge.failed\"]}]" $S
                                                               # "did not send invoice.paid, ...: Weft added what was missing"
curl -H 'authorization: Bearer sk_test_stand_in' -H 'stripe-version: 2025-03-31.basil' \
  127.0.0.1:4706/v1/webhook_endpoints                          # invoice.paid is among its events, and charge.failed still
curl -d '{"may": "read"}' $S/key     # the event taken off once more: "... the key in WEFT_STRIPE_SECRET_KEY may not add ..."
curl -d '{"may": "none"}' $S/key                               # "could not check ...: the key ... may not read webhook endpoints"
```

Started once more after the event was added, it said "sends every event Weft acts on". `/healthz` answered each time, and
after the last two `$W billing checkout` still gave a link. Last run 24 December 2026.

### 76. Abuse controls

The stack with the three settings (decision 0088):
`WEFT_OPEN_SIGN_UP=1 WEFT_SIGN_UP_MIN_ACCOUNT_DAYS=30 WEFT_PROJECTS_PER_DAY=2 WEFT_SERVERS_PER_DAY=1 tools/e2e/up.sh`.
The control plane logs "held back (decision 0088): a team of one's own only for a GitHub account at least 30 days old;
each team adds at most 2 projects and 1 server a day". The GitHub stand-in says a login ending in `-new` was made an
hour ago and every other in 2011.

```sh
$W projects create site --repo acme/site      # exit 6, the name taken: its slot is given back
$W projects create shop --repo acme/shop      # created
$W projects create edge --repo acme/edge      # created
$W projects create docs --repo acme/docs      # exit 9: "This team has added 2 projects in the last 24 hours, as many
                                              # as this control plane allows in a day: the next can be added in 24 hours."
$W --json projects create docs --repo acme/docs   # {"code": "rate_limited", ...}, exit 9
$W servers connect 203.0.113.10 --user deploy     # connected
$W servers connect 203.0.113.11               # exit 9, "added 1 server in the last 24 hours"
$W servers remove <the first>                 # removed
$W servers connect 203.0.113.11               # still exit 9: a server removed still counts for the day
```

`allowance_taken` in Postgres then held 2 project slots and 1 server slot.

`weft login` as mona-new, signed in at the stand-in in Chrome, then "Sign the CLI in": the browser and the CLI (exit 4)
both said "mona-new's GitHub account is 0 days old: a team of your own here needs one at least 30 days old, in 30
days. A member of a team can add you now with `weft members add mona-new`." `weft login` as hubber gave a team of
their own; its third project that day was refused with exit 9, as the operator's had been: each team has its own
allowance. `weft members add mona-new` with hubber's token, then `weft login` as mona-new: signed in, on hubber's team.
Through `weft mcp` with hubber's token, `create_project` answered `isError` with the same words and `(rate_limited)`.

Then the dashboard at `http://127.0.0.1:4700/`:

- Signed in as mona-new before being added: "You are not on a team yet", then the same words as the CLI, with
  `weft members add mona-new` as code.
- Signed in as hubber, "New project" for a third project that day: the form said the team's allowance was spent, in
  the same words, and the project list kept its two.

Every screen was looked at at 1280 and 390 px, in light and dark; nothing scrolled sideways. The only failed
responses were the 401s before signing in, mona-new's 403s from `/v1/me` and `/v1/projects`, and the 429 of the
refused project. Last run 6 December 2026.

### 77. Reports, the reputation check and takedowns

The stack open to sign-up, with the Web Risk stand-in (decision 0089): `WEFT_OPEN_SIGN_UP=1 WEFT_E2E_WEB_RISK=1
tools/e2e/up.sh`. The control plane logs "each production's address is checked with Web Risk at
http://127.0.0.1:4707". `$W projects create site --repo acme/site`, `$W deploy site`: live at site.weft.localhost.

Reports, with no account, at `http://127.0.0.1:4700/report`:

- `GET /report?address=https%3A%2F%2Fsite.weft.localhost%2Flogin`: 200, the form with the address filled in.
- The form posted with that address, "phishing" and what was seen: 200, "Thank you".
- JSON from a program, `https://main--site.preview.weft.localhost/`, phishing: 201 `{"taken":true}`.
- JSON for `https://example.com/`: 400 `invalid_input`, "That address is not served here: only apps on this control
  plane can be reported to it".
- The form posted with `"><script>alert(1)</script>` as the address: 400, the form again with "That is not a web
  address" as an alert, and no `<script>` in the page.
- `$W abuse`: one report waiting, "site (team_default) phishing reported 2 times", with the first address and words.

The reputation check: `POST :4707/_stand-in/listings` listed `https://site.weft.localhost/` as social engineering.
The check's next pass, 24 s later, asked about it once and logged "the reputation check took an address
down: Google's Web Risk lists it url=https://site.weft.localhost/". Then `site.weft.localhost` was NXDOMAIN at :5353;
`$W abuse` said no report was
waiting (the takedown closed it) and listed site "taken down by this control plane's reputation check: Google's Web
Risk lists https://site.weft.localhost/ for phishing"; `$W deploy site` failed with exit 4 in the same words;
`$W activity` said "reputation check: took site down"; the router answered 404 for it after the agent's next turn; and
`$W uptime site` still counted the one check made before the takedown.

`$W abuse restore site`: its name answered again within seconds and the router served it. The listing stayed. The
control plane, started again (so it forgot when it last asked), asked about site at once and left it up: "No report is
waiting, and no project is taken down". The key appeared in neither the control plane's log nor the stand-in's.

Then the dashboard: `$W members add octocat`, `$W abuse takedown site --reason "Phishing for a bank's customers"`, and
octocat signed in at the stand-in. The projects list showed site with a red dot, "Taken down · Phishing for a bank's
customers", and no link to its address (its name's is the row's only link). Its page showed no address or uptime badge
under the name, and above the tabs: "site was taken down by this control plane's operator: Phishing for a bank's
customers. It serves nothing; ask the operator if this is wrong." The deployment card below ("Ready", "Production",
main) links to no address: before the follow-up it still linked to site.weft.localhost. Nothing offers to deploy it
either: "Deploy a branch" is gone from beside the Deployments heading, since every deploy would be refused. weft.sh's footer, built with `pnpm --dir web/site build`, ends "Source on GitHub · Docs · Report
abuse", the last linking to `/report` (`PUBLIC_REPORT_URL`). Every screen was looked at at 1280 and 390 px, in light
and dark; nothing scrolled sideways. The only failed responses were the 401s of `/v1/me` and `/v1/projects` before
signing in. Last run 6 December 2026.

### 78. Runtimes from Weft

srv_a's agent started with no Node on its `PATH` (`PATH=/usr/sbin:/usr/bin:/sbin:/bin`; this sandbox's Node is in
`/opt/node22` and `/usr/local/bin`), building and running in runc containers, fetching from nodejs.org and the npm
registry (decision 0090; behind this sandbox's proxy, `SSL_CERT_FILE` names its roots). acme/runtime, from
`repos.sh`, asks for Node `20.x` by `engines.node` and pnpm by `packageManager: pnpm@9.15.0`; its build writes the
versions it ran on, and its server answers with those and its own.

```sh
$W projects create runtime --repo acme/runtime && $W deploy runtime && ready runtime
$W logs runtime | grep -E 'Node|pnpm 9'   # Node 20.20.2, fetched from nodejs.org; pnpm 9.15.0, fetched from registry.npmjs.org
r runtime.weft.localhost /                # built on v20.20.2 with pnpm pnpm/9.15.0 ...; running on v20.20.2, pnpm 9.15.0
$W deploy runtime && ready runtime        # its log: Node 20.20.2, kept on this server; pnpm 9.15.0, kept on this server
$W run runtime "node --version && pnpm --version"   # v20.20.2, 9.15.0
$W deployments list runtime               # under each deployment built since: runs on Node 20.20.2 with pnpm 9.15.0
```

The dashboard's Deployments tab for runtime, production's "Runs a web process" opened, lists "A web process, `pnpm run
start`" and "On Node 20.20.2 with pnpm 9.15.0", at 1280 and 390 px, in light and dark, with nothing sideways.

Then a rebuild on the Node its build ran on. A mirror in a folder published Node 20.99.0 (a stand-in) as the newest
20.x beside 20.20.2, and the agent was started again with `WEFT_NODE_DIST=file://<the mirror>/dist`, after production's
`builds/<project>/<revision>.deploy.json` was moved aside, so it told the control plane it lacked that build. The
control plane handed out its rebuild naming the toolchain the revision's build ran on: the rebuild's log said "Node
20.20.2, kept on this server" (the mirror listed 20.99.0 as the newest 20.x LTS release), its spec recorded 20.20.2 with pnpm
9.15.0, and the app still answered "running on v20.20.2". The runtimes feature's rebuild scenario fails without the
control plane's part (it served the newer LTS release). The agent was then started again on nodejs.org. Last run 6
December 2026.

### 79. Pull request comments from each team's installation of the GitHub App

On a fresh stack (`tools/e2e/down.sh --wipe`, `repos.sh`, `up.sh`), which plays Weft's GitHub App (flow 23) and sets
no `WEFT_GITHUB_TOKEN`: the control plane says "private repositories are cloned and pull requests commented through the
GitHub App weft-e2e". The GitHub stand-in (`tools/e2e/github-prs.mjs`) takes a token the App was given only for the
repositories it covers and only if it writes pull requests, writes as `weft-e2e[bot]` with it, takes any other token as
the operator's (`weft-operator`), and lets only a comment's author edit it, as GitHub does. `deliver` below is GitHub's
delivery signed with the webhook secret, read from its file.

```sh
$W members add octocat        # then install the App on acme for "shop site" as octocat, signing in at the stand-in
$W projects create shop --repo acme/shop && $W deploy shop && ready shop
# push a feature/login branch to acme/shop, then:
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=7'
deliver push '{"ref":"refs/heads/feature/login","after":"<commit>",...,"installation":{"id":1}}' && ready shop
curl http://127.0.0.1:4701/_comments
```

Pull request #7 had one comment, by `weft-e2e[bot]`, saying "Ready" at
`https://feature-login--shop.preview.weft.localhost` with its deployment and commit: the control plane had asked the
App's installation for a token that writes acme/shop's pull requests alone. Such a token reads no code here: the
stand-in serves a private repository's git only to a token asked for its contents. `counter`, made from acme/counter
(which the installation did not cover), with pull request #8 open from `feature/x`, got no comment, and the control
plane logged "Weft's GitHub App could not give a token for a pull request's comment", with `name=counter`,
`repo=acme/counter`, `error=GitHub said: There is at least one repository that does not exist or is not accessible to the
parent installation.` and `commenting="nothing"`. Started again with `WEFT_GITHUB_TOKEN=stand-in` (and its environment
otherwise as it was), a `pull_request` `synchronize` for #8 was commented by `weft-operator`, the log ending
`commenting="with WEFT_GITHUB_TOKEN instead"`, while #7's comment stayed one, by the App. With the App installed on acme again for `shop site counter`, the
next update of #8 added a comment by `weft-e2e[bot]` beside the operator's, which the App may not edit, and the one
after edited the App's, still two. `grep ghs_` over the control plane's and agent's logs finds nothing. Last run 6
December 2026.

### 80. A busy server adds a server in DigitalOcean, and its busiest app moves there

A control plane on :4790 with data in memory, `tools/e2e/cloud.mjs` on :4792 and all three providers' API URLs
pointed at it, and srv_own as a real agent and router (`WEFT_MEMORY_MB=4096 WEFT_CPUS=1`, its router on
127.0.0.1:8091, started under `umask 022`). Two repositories in a local git folder (`WEFT_GIT_BASE=file://...`),
each a Procfile `web: python3 server.py` whose server answers its own name and runs a thread that keeps a processor
busy for part of each second: acme/hot about 65% of the time, acme/warm about 30%.

```sh
DIGITALOCEAN_TOKEN=e2e-do $W clouds connect digitalocean --region fra1 --max-servers 2
$W projects create hot --repo acme/hot && $W deploy hot
$W projects create warm --repo acme/warm && $W deploy warm
$W metrics hot; $W metrics warm; $W activity; $W servers list
```

Connecting said "Connected digitalocean in fra1: ... about $48.00 a month at most: $24.00 each". Both apps were built
and run in runc on srv_own (1024 of 4096 MB) and answered `hot` and `warm` through its router. `weft metrics` gave hot
about 38.4 s of CPU each minute and warm 17.5 s: 93% of srv_own's one processor. Three whole minutes after that began,
the activity log said "autoscaler: added srv_tacyhv8j6459vmqq in digitalocean, near its limit: 1 of 2 servers, so one
more and Weft adds no more; raise it with `weft clouds limit digitalocean 4`", because "apps set aside 1024 of 4096 MB
on active servers (25%); srv_own's apps used 93%, 93% and 93% of its 1 processor in the last 3 minutes, above 80%, and
no quiet server has room for one of its apps": memory alone would have added nothing. The stand-in held droplet 1,
`weft-srv-tacyhv8j6459vmqq`, in fra1. A real agent and router were then started with that server's id, as its install
would on a booted droplet (127.0.0.2, 4096 MB, two processors), and it came online with nothing on it.

Once the five-minute cooldown had passed, the log said "autoscaler: moving hot's production from srv_own to
srv_tacyhv8j6459vmqq", because "srv_own's apps used 93%, 93% and 93% of its 1 processor in the last 3 minutes, above
80%; srv_tacyhv8j6459vmqq is quiet and has room for it". hot, built again there from the same commit, was running on
the new server ten seconds later, and `weft servers list` showed warm on srv_own and hot on the new server, "srv_own
forwards its requests until its names point at srv_tacyhv8j6459vmqq": hot answered 200 through either router, warm 200
through srv_own's. From then on hot used about 38.5 s a minute on the new server (32% of its two processors) and warm
17.7 s on srv_own (29.5%), and the autoscaler wrote nothing more. (The uptime check, which cannot look up
`*.weft.localhost` from the control plane, said both productions were down, as in any local run.) Ten minutes after
the switch the log said "autoscaler: moved hot's production from srv_own to srv_tacyhv8j6459vmqq": "it runs there, and
the names point there"; srv_own's router then answered 404 "No app is deployed at hot.weft.localhost." while the new
server's answered `hot`. Last run 6 December 2026.

Run again on 23 December 2026 for the labels (decision 0093), on Postgres with the Hetzner stand-in and plain processes:
srv_a (2048 MB, one processor) ran the previews of shop and hot, hot keeping 90% of its processor busy, and srv_b
(4096 MB) was labelled `prod`. Nothing moved to srv_b: "autoscaler: added srv_…", as "no quiet server that takes one of its
apps has room for it", and, once that server called in with 200 MB, "autoscaler: held at the limit of 1 server in
hetzner". From nothing again, with srv_c (3072 MB) labelled `preview` beside srv_b: "autoscaler: moving hot's previews from
srv_a to srv_c", and hot's previews ran there 20 seconds later. Other work on the machine that takes hot's processor
from it for a minute makes srv_a busy no more, and the walk then waits for nothing.

### 81. Builds on a build server, handed over in the team's bucket

A control plane on :4790 with data in memory and `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, moto on :5057 with a bucket
`bs-weft` (flow 24), and two real agents with their routers, started under `umask 022` with their data in `/tmp`:
srv_app (2048 MB, router on 127.0.0.1:8091) and srv_build (2048 MB, 127.0.0.2:8091). Two repositories in a local git
folder (`WEFT_GIT_BASE=file://...`): acme/shop, a Procfile app (`web: python3 server.py`) that answers its version,
with a Dockerfile beside the Procfile and a `feature` branch; and acme/broken, whose `buildCommand` exits 1.

```sh
AWS_SECRET_ACCESS_KEY=x $W storage connect --endpoint http://127.0.0.1:5057 --region us-east-1 --bucket bs-weft --access-key-id x
$W servers label srv_app prod,preview; $W servers label srv_build build
$W projects create shop --repo acme/shop && $W deploy shop
$W projects create broken --repo acme/broken && $W deploy broken
$W deploy shop --branch feature
# srv_build's agent stopped, a new commit pushed to main
$W deploy shop
```

shop's deploy was ready a second after it was made, and srv_app's router answered `shop v1 at /` (srv_build's: 404).
`weft logs shop` said "built ahead on srv_build and kept in the team's bucket, for the server that runs it", then "took
the build from the team's bucket: nothing was cloned or built". The deployment listed the build server's warning,
"Dockerfile: (whole file): present, but Procfile takes precedence, so it is not used". The bucket held the build
(`weft/images/<project>/<revision>.tar.gz`) and what production's builds keep (`weft/cache/<project>/production.tar.gz`);
srv_build kept only the build's log, srv_app the build and its variables. broken's deploy failed with
"built on srv_build: `echo failing on purpose >&2; exit 1` exited with 1:" and its output, and srv_app built nothing of it
(`weft deployments list` showed only the last line, so it now names the build server too: "built on srv_b: ...").
The `feature` preview was built ahead the same way, taken by srv_app from the bucket, and smoke-tested there: "smoke
test: GET / answered 200 in 3 ms" (no screenshot: Chrome does not draw in this sandbox, see "Known fixes"). With
srv_build's agent stopped, the next deploy of main waited until srv_build counted as offline (33 s), then srv_app built
it itself ("kept this build in the team's bucket, for any server that lacks it") and served `shop v2 at /`; `weft servers
list` showed srv_build offline. Last run 6 December 2026.

Run again on 23 December 2026 with a control plane on Postgres and an app whose build takes 20 seconds, for what the queue
hands out while a build server holds a prebuild. srv_build relabelled `prod` part way through: srv_app was given nothing
until the prebuild was done, then took the build from the bucket. srv_build killed part way through: srv_app was given the
deploy once the lease had run out and srv_build counted as offline (44 s), and built it; srv_build back again was given
nothing, and the prebuild was closed.

Run on 23 December 2026 with two kinds of processor, on `up.sh`'s stack with moto: srv_a as the app's server and srv_build,
real agents on x86_64, and srv_arm played with `curl` as an agent that says `"arch": "aarch64"` and builds for others.
With srv_arm the only one labelled `build`, srv_a built shop's deploy itself, and srv_arm, asking all the while, was given
nothing. With srv_build beside it, srv_build built the next one ahead and srv_arm was given nothing again. Once srv_arm
said `riscv64`, or no kind, as an agent of a release before, it was given the build, as before. Then the autoscaler, with
the Hetzner stand-in: the server Weft made (x86_64) ran shop, and the only other with room was aarch64: "autoscaler: kept
srv_…: shop's production fits on no other server (srv_own has room, but another kind of processor than srv_…)". When that one
said x86_64, the next look drained the server and booked shop onto it.

Run on 23 December 2026 with nothing labelled by hand, on `up.sh`'s stack with moto: srv_a runs quick and slow, srv_b beside
it has nothing to do. slow's `release:` command takes 25 seconds. slow was deployed again, and quick 3 seconds later.
Before an idle server built for a busy one, quick's build began 22.4 s after its deploy, on srv_a, once slow's was over. With
it, 0.1 s after its deploy, on srv_b, its `release:` command there too; when srv_a was done with slow, `weft logs quick` said
"took the build from the team's bucket: nothing was cloned or built", and `weft servers list` showed both apps on srv_a
still. Then srv_b's agent was killed in the middle of a build of quick, with srv_a at work on slow: once srv_b's lease had run
out, srv_a built quick itself, and it went live.

### 82. Crons that run a command

A control plane on :4790 with data in memory, and one real agent with its router started under `umask 022` with its
data in `/tmp` (srv_a, 2048 MB, router on 127.0.0.1:8091), running builds and apps in runc ("builds run in containers,
each command held to its limits"). Two repositories in a local git folder (`WEFT_GIT_BASE=file://...`), each a
`python3 server.py` that answers `shop at <path>`: acme/shop, whose platform.json has three crons,

```json
{ "command": "echo tick for $SHOP_NAME at $(date -u +%H:%M:%S)", "schedule": "* * * * *" },
{ "command": "sleep 100; echo slow one done", "schedule": "* * * * *" },
{ "command": "rm server.py && echo removed server.py from the copy; exit 3", "schedule": "*/2 * * * *" }
```

and acme/digest, whose Procfile is `web: python3 server.py` and `cron-digest: * * * * * echo digest from the Procfile,
$(ls server.py)`.

```sh
$W projects create shop --repo acme/shop && $W projects create digest --repo acme/digest
$W env set shop SHOP_NAME Acme --environment production
$W deploy shop && $W deploy digest
$W deployments list shop; $W deployments list digest
# three minutes later
$W logs shop; $W logs digest
curl --noproxy '*' -H 'Host: shop.weft.localhost' http://127.0.0.1:8091/after-crons
# the agent stopped while a cron ran, then started again
```

Both deploys were ready within seconds, and `weft deployments list shop` named each cron: "runs: a cron running `echo
tick for $SHOP_NAME at $(date -u +%H:%M:%S)` at * * * * *", and the same for the other two; digest's said "runs: a cron
running `echo digest from the Procfile, $(ls server.py)` at * * * * *". From the next minute, `weft logs shop` showed,
from the process `cron`, "$ echo tick for $SHOP_NAME at ...", "tick for Acme at 18:13:00" and "exited with code 0 after
79 ms", once a minute. The slow cron started at 18:13; at 18:14 the logs said "skipped `sleep 100; echo slow one done`:
its last run on this server is still going", and at 18:14:40 "exited with code 0 after 100 s"; it started again at
18:15. At 18:14 (an even minute) the third said "removed server.py from the copy" and "exited with code 3 after 81 ms",
and production still answered `shop at /after-crons`: what a cron removes goes with its copy. digest's cron printed
"digest from the Procfile, server.py" and "exited with code 0" each minute, and digest answered through the router.

The agent was then stopped while the slow cron ran. Its container went as the next agent's runner started, as a build's
does, but its copy of the build and its log stayed in `<data>/runs`; the agent now clears that folder as it starts
(a test holds it), and the next start left it empty. Last run 6 December 2026.

### 83. Deploy from a folder

A control plane on :4790 with data in memory, one real agent with its router (srv_hand1, router on 127.0.0.31:8093)
under `umask 022`, running builds and apps in runc, and the real CLI. The folder is `site/`: a Procfile (`web: python3
server.py`), a `server.py` that answers `/` with its `message.txt` and `/ls` with the names in its folder, `message.txt`
("hello from my laptop"), `public/index.html`, a `.env` and `node_modules/x/index.js`. It is not a git checkout.

```sh
cd site
$W deploy shop --folder . --dry-run          # packs, sends nothing, says what it would deploy
$W deploy shop --folder . --branch feature/login
$W deploy shop --folder .
curl --noproxy '*' -H 'Host: shop.weft.localhost' http://127.0.0.31:8093/      # and /ls
$W projects create mono --repo acme/mono --root-directory apps/web && $W deploy mono --folder .
```

Without a bucket: the dry run said "Packed 4 files (557 bytes) from <the folder's whole path>. Nothing was sent." and
the plan. Each deploy said "Uploaded to the control plane." and "Deploying shop (...) as rev_...: building."; each build
logged "unpacked the folder uploaded for this deploy: 4 files" and went ready running `python3 server.py`. The router
answered shop.weft.localhost/ with "hello from my laptop" and /ls with "Procfile message.txt public server.py": no
`.env`, no `node_modules`. The preview asked for sign-in (401). Once a build had ended, the agent's fetch of its upload
answered 404 "... it went once its build ended ...; deploy the folder again". mono's build logged "the folder holds no
apps/web, so it is taken as the project's root directory, apps/web" and mono.weft.localhost/ answered too. Before the
agent ran, a claim made by hand showed the build's work with `commit: null` and `upload: {url:
/v1/agent/uploads/upl_..., bytes, sha256}`; that URL gave the archive to the agent's token and 401 to the operator's.

With a bucket: the control plane restarted with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, moto on 127.0.0.1:5057 with a
bucket `up-weft`, connected with `weft storage connect` (moto's stand-in key `x`).

```sh
$W --json uploads create shop --bytes <n> --sha256 <sum>   # place bucket, method PUT, a signed URL
curl -X PUT --data-binary @site.tgz -H 'content-type: application/gzip' '<that URL>'   # no Weft token
$W deploy shop --upload <its id>
$W deploy shop --folder . --branch feature/login
$W deploy shop --upload <an upload never sent>
# another upload of the same size and sum, sent 607 random bytes by its URL, then deployed
```

The archive sat in the bucket at `weft/uploads/<project>/<upload>.tar.gz`, 607 bytes, its exact size; the deploy went
ready and served "hello from my laptop", and afterwards the bucket held no uploads, but held the build under
`weft/images/` and the build cache under `weft/cache/`. `weft deploy --folder` said "Uploaded to the team's bucket."
and its preview went ready. The upload never sent was refused, exit 6: "has not arrived whole yet: send all of it to
the URL it was given, then deploy it". The other archive of the same size was taken (the control plane checks the
size), and its build failed on the server: "the folder's archive is not what was uploaded (its size or SHA-256
differs): deploy the folder again", with production still serving.

Again on 9 December 2026, on the stack on :4700 with the agent rebuilt after an upload's folders came to be 0755 (the
fuzzer's finding, decision 0117): `weft deploy fold224 --folder .` of a folder with `app/` and `public/` went to
production, and its app's `/modes` (each folder's mode as the running app sees it) answered `./app 755` and
`./public 755`. Then an archive made by hand whose `build/app/` entry says mode 0377 (its owner may not list it), sent
with `weft --json uploads create` and a `PUT`, and `weft deploy fold224 --upload <id>`: the build logged "unpacked the
folder uploaded for this deploy: 4 files", went to production, served "hello from a folder", and `/modes` answered
`./app 755`. No `.*.unpacking` folder was left under the agent's data. Last run 9 December 2026.

### 84. Which apps run, idle and sleep, and how many more fit

A control plane on :4790 with data in memory, one real agent with its router (srv_as1, router on 127.0.0.41:8093,
`WEFT_MEMORY_MB=4096`) under `umask 022`, running builds and apps in runc, and the real CLI. The app is flow 83's
folder.

```sh
$W projects create shop --repo acme/shop && $W projects update shop --freeze-previews 3
$W deploy shop --folder . && $W deploy shop --folder . --branch feature/login
curl --noproxy '*' -H 'Host: feature-login--shop.preview.weft.localhost' -H "x-weft-protection-bypass: <token>" http://127.0.0.41:8093/
$W deployments list shop          # again over the next minutes; and --json, and MCP's list_deployments
$W servers list
kill <the agent>                  # then, three minutes later, both again
```

Both deployments read `running` once built, and `weft servers list` said "shop previews, shop; 2 running; room for 6
more productions or 13 more projects' previews" (4,096 MB less the 768 its two apps set aside). The router's
`load.json` held each app's mode and last visit. A minute after the preview was opened it read `idle`, with "idle for
1 minute: freezes in 2 unless someone opens it" under it; `--json` and MCP gave its `app` as `idle` on srv_as1 with
`freeze_after_seconds: 180` and `freezes_in_seconds` counting down, and production's as `running` with nothing about
freezing. Three minutes after the visit it read `frozen` ("frozen: the next visit wakes it") and the server "1 running,
1 frozen". Opening it again answered 200 in 0.12 s, and it read `running` 18 s later. With the agent stopped, three
minutes on, neither deployment carried an `app` and the server, offline, listed no states.

The dashboard on the e2e stack (`tools/e2e/up.sh` on these binaries, shop's previews set to freeze after 2 minutes),
signed in as octocat at 1280 and 390 px wide: shop's preview, opened with a bypass token, read "Idle" (a ring) with
"Idle for 1 minute: freezes within a minute unless someone opens it." under it, and production "Running"; srv_a's row
said "1,024 MB of 2,048 MB set aside · room for 2 more productions or 4 more projects' previews" and, beside its
apps, "1 running, 1 idle, 1 frozen". Once frozen, the row read "Frozen" with "Frozen: the next visit wakes it." and
the server "1 running, 2 frozen". Nothing scrolled sideways; the only failed responses were `/v1/me` and
`/v1/projects` before signing in. Last run 6 December 2026.

### 85. Where each custom domain stands

The e2e stack (`WEFT_E2E_HTTPS=1 tools/e2e/up.sh`), whose control plane checks custom domains with
`WEFT_DOMAIN_RESOLVER=127.0.0.1:5354` (the DNS stand-in, records made at :4708) and `WEFT_DOMAIN_HTTPS_PORT=8443`,
trusting the stack's throwaway authority (`$E/ca`) as browsers trust Let's Encrypt; srv_a's router serves HTTPS on
:8443 with the certificates in `data-a/certs`. shop's production is live on srv_a, at 127.0.0.1
(`WEFT_DNS_PRIVATE_ADDRESSES=1`).

```sh
dns() { curl -s --noproxy '*' -XPOST http://127.0.0.1:4708/_stand-in/records -d "$1"; }
$W domains add shop www.shop.example.com                    # no record yet
dns '{"name":"shop.example.com","cname":"cname.vercel-dns.com"}' && $W domains add shop shop.example.com
dns '{"name":"www.shop.example.com","cname":"shop.weft.localhost"}' && $W domains list shop   # again 20 s later
tools/e2e/cert.sh www.shop.example.com && $W domains list shop                               # 20 s later
dns '{"name":"inside.example.com","a":["10.0.0.7","169.254.169.254"]}' && $W domains add shop inside.example.com
dns '{"name":"down.example.com","servfail":true}' && $W domains add shop down.example.com
dns '{"name":"www.shop.example","cname":"shop.weft.localhost"}' && $W domains add shop www.shop.example
dns '{"name":"shop.example.com","a":["127.0.0.1"]}'
$W domains list shop; $W domains list shop --json            # and MCP's list_domains
```

Adding `www.shop.example.com` gave its record, `CNAME www.shop shop.weft.localhost` at example.com, and "DNS has no
record for it yet: make the record shown."; `shop.example.com`, still a CNAME to Vercel, "It points at Vercel
(cname.vercel-dns.com): change it to the record shown." Once `www.shop.example.com` pointed at shop's name, the list
still said `waiting` (the check kept from a moment before), and 20 s later `certificate`, "nothing answered HTTPS at
127.0.0.1". With its certificate on the router it read `live`, with no sentence under the table, and curl, trusting
the authority, had 200 from https://www.shop.example.com:8443/. `inside.example.com` read `elsewhere`, "It points at
10.0.0.7, 169.254.169.254", and no check connects to either: HTTPS is asked of production's own addresses alone;
`down.example.com` `unchecked`, "the resolver answered Server Failure"; `www.shop.example` `http`, "Live over HTTP: it
points at production, and no public authority issues certificates for its name."; and `shop.example.com`, now an A
record at 127.0.0.1, `certificate`, "HTTPS at 127.0.0.1 has no certificate for shop.example.com yet". `--json` and
MCP gave each `status` and `status_detail`. Checking all five afresh took 16 ms; read again within 20 s, 11 ms.
The first run found the router's refusal printed raw ("received fatal alert: AccessDenied"); the probe now says it
has no certificate for the name yet, as for every other way a server refuses one.

In the dashboard, signed in as octocat, shop's Domains tab gave each domain a badge beside it: "Live" alone for
`www.shop.example.com`; "No certificate yet", "Points elsewhere", "Live over HTTP" and "Not checked" for the others,
each with the CLI's sentence above its record. At 1280 and 390 px, light and dark, nothing scrolled sideways; the first
look at 390 px found Remove dropping under a long domain, so the badge now wraps under the domain and Remove stays at
the top right. Last run 6 December 2026.

### 86. A project's own build settings

The e2e stack (`WEFT_E2E_HTTPS=1 tools/e2e/up.sh`), restarted on this tree's binaries (Postgres kept, so migration
0058 ran on start). `acme/plain` is a bare repository in `$E/git` holding only `README.md`; `acme/site` has the
vercel.json `{"cleanUrls": true, "outputDirectory": "public", ...}`.

```sh
$W projects create plain --repo acme/plain
$W projects update plain --build-command "mkdir -p out && echo '<h1>Mine</h1>' > out/index.html" --output-directory out
$W deploy plain && ready plain && r plain.weft.localhost /
$W projects update plain --build-command "mkdir -p out && echo '<h1>Changed</h1>' > out/index.html"
$W deploy plain && ready plain && r plain.weft.localhost /
$W projects create site2 --repo acme/site
$W projects update site2 --build-command "echo built by the project command" --output-directory nowhere
$W deploy site2 && ready site2 && r site2.weft.localhost /about && $W deployments logs site2 <id>
cd <a clone of acme/plain> && $W dev plain               # refused
$W projects update plain --dev-command 'python3 -m http.server $PORT' && $W dev plain   # refused until --accept-command
$W dev plain --accept-command   # then curl it (decision 0033, changed 21 December 2026)
```

`projects update plain` showed `install (the repository's or its framework's)`, `build mkdir -p out && ...`, `output
out`. Its deploy ran on srv_a, read "runs: the router, serving the files in `out`", and the router answered
`<h1>Mine</h1>`; with the build command changed, the next deploy answered `<h1>Changed</h1>`. site2's deployment
served `public` (`/about` answered `<h1>about</h1>`) with the warning "vercel.json: outputDirectory: set here, so the
project's output directory `nowhere` is not used", and its build log showed `$ echo built by the project command`:
vercel.json wins setting by setting, and the project's settings fill what it leaves unset. `weft dev plain` in a
clone of `acme/plain` exited 3 with "no dev command here: ... or set the project's with `weft projects update
--dev-command`"; with the dev command set it said "plain runs at http://plain.localhost, with its 0 preview variables:
python3 -m http.server $PORT", and `curl -H "Host: plain.localhost" http://127.0.0.1/README.md` had `# plain`.

The dashboard, on the same stack (its control plane serving this tree's `web/dashboard/out`), signed in as octocat
through the GitHub stand-in: plain's Settings tab read "Builds with: Its own build command `mkdir -p out && ...`,
output directory `out`, development command `python3 -m http.server $PORT`, where `vercel.json` does not set the
same; the framework Weft finds fills the rest." Its Change button opened the four fields filled with what the project
keeps; the build command set to write `site/index.html`, the output directory to `site` and the development command
emptied, Save said "Saved: the next build of plain uses its own build command ..., output directory site." and the line
changed to match; `../up` as the output directory was refused in the API's words. `$W deploy plain` then read "runs:
the router, serving the files in `site`" and the router answered `<h1>From the dashboard</h1>`. Importing `storefront`
from the Vercel stand-in on the Projects page (into `store4`, and `store5` at 390 px) said "Carried the build settings
made on Vercel's dashboard: build command `npm run build --if-present`." under the import's notice. Both screens were
looked at at 1280 and 390 px, light and dark, with nothing scrolling sideways. Last run 6 December 2026.

### 87. Full metrics from the router

The stack of flow 1 (`tools/e2e/up.sh`, with `WEFT_E2E_HTTPS=1`) on this tree, restarted so its router is this tree's.
`shop6` is the `acme/shop` app of flow 85, deployed on srv_a.

```sh
r shop6.weft.localhost /orders/1234                       # three times
r shop6.weft.localhost '/orders/98?token=hunter2'         # twice
r shop6.weft.localhost /users/550e8400-e29b-41d4-a716-446655440000
r shop6.weft.localhost /assets/0123456789abcdef0123/app.js
WEFT_LINKS_VIA=http://127.0.0.1:8080 $W metrics shop6 --full          # and --minutes 20160, and --json
r shop6.weft.localhost '/.weft/metrics?grant=<the link's>&minutes=60' -D -   # then HEAD, POST, changed, other hosts
tools/e2e/down.sh && tools/e2e/up.sh && WEFT_LINKS_VIA=... $W metrics shop6 --full
weft mcp                                                  # get_full_metrics for shop6, then for nosuch
```

`weft metrics shop6 --full` said "shop6, the last 60 minutes, from 1 server: 8 requests (8 2xx, ...), 443 B sent",
then its busiest routes, `/orders/:id` 5, `/`, `/assets/:id/app.js` and `/users/:id` 1 each, and its slowest
requests, `GET /orders/1234` first at 7.3 ms, with `GET /orders/98` and no query; `--minutes 20160` said "the last 14
days". `--json` held one link, srv_a's, `https://shop6.weft.localhost/.weft/metrics?grant=…`, good for 300 s, and the
same counts; "hunter2" was nowhere in it. Through the router the link answered 200 `application/json` (1,409 bytes)
with `no-store`, `nosniff`, `no-referrer`, `access-control-allow-origin: *` and `noindex`; HEAD 200; POST 405; a grant
with one character changed, no grant, the link asked on shop's, storefront's, plain's or site2's host, and the whole
log's grant on the metrics path, 404 "No such metrics here." (the whole log's grant still opened the log, and the
metrics grant did not). At 00:31 the router wrote the 00:29 minute to `data-a/metrics/<shop6's id>/<day>.jsonl`
(0600, one line, no "hunter2"); after the whole stack was stopped and started again, `--full` read the same 8 requests
from it. A project no server routes: "no server routes an app of quietfm, so none keeps its metrics", exit 5, and
`--json` an empty list. Without `WEFT_LINKS_VIA` the CLI named `srv_a: ...` (the proxy refused the name), printed
nothing of what was counted and exited 7. `weft mcp` listed `get_full_metrics`, which gave the same kind of link, and
an error for a project that does not exist.

The dashboard, after `tools/e2e/cert.sh shop6.weft.localhost` gave shop6 a certificate from the stack's authority (what
the router's ACME client does on a server): a Playwright script opened shop6's Metrics tab at 1 hour, then 14 days, in
Chromium launched with `--host-resolver-rules="MAP *.weft.localhost 127.0.0.1:8443"`, signed in as octocat at 1280
and 390 px, and noted each answer to a `/.weft/metrics` link with its grant masked. The browser fetched srv_a's link itself, over TLS, `&minutes=60` for the hour and `&minutes=20160` for 14 days, and
each answered 200 with `access-control-allow-origin: *`. Under the hour's charts (the control plane's minutes, with
memory) "Busiest routes" listed `/` 21, `/api/tick` 18, `/orders/:id` 14, `/users/:id` 3, `/assets/:id/app.js` 1 and
`/status/:id` 1, and "Slowest requests" `GET /api/tick` at 118 ms first, `GET /orders/1234` among them, no query
anywhere and no "hunter2" on the page. "14 days" drew three figures (no memory, which only the control plane keeps),
"Requests per 4 hours" with the bar Mon 7 Dec 00:00–04:00, the same two tables and "Every hour". Nothing scrolled
sideways at either width; at 390 px a path breaks only after a slash. Before the certificate, the page named the
server instead: "Left out of the busiest routes and slowest requests: srv_a (its router did not answer)". Comparing the
hour minute by minute with the control plane's showed the control plane had lost two minutes the router kept (00:51's
15 requests read 0, with its CPU): the agent sent them again without their requests once the router restarted. That is
fixed in the next commit. Last run 7 December 2026.

The fix, on a stack started again on its binaries: a script sent shop6 one request over TLS every 0.2 s for 270 s,
counting by the minute what was answered, and restarted only the router (`tools/e2e/router.sh`) at 01:26:53, 01:28:08
and 01:29:13. `weft metrics shop6` then read 240, 258, 251, 249 and 143 requests for 01:26 to 01:30, where the
router had answered 241, 258, 252, 250 and 143 (the script's, the uptime check's one a minute, and 01:26's three 502s
as the app started): a restart lost the one request of the router's last second. Before the fix, the same run with
restarts at 01:16:34, 01:17:49 and 01:18:54 read 196, 218 and 196 for minutes the router answered 252, 254 and 253 in.

### 88. The router restarted under traffic

The stack of flow 87 on this tree, shop6 with its certificate from `tools/e2e/cert.sh`. systemd stops the router with
SIGTERM on every restart, and so does `tools/e2e/router.sh` (`pkill`).

```sh
for i in 1 2 3 4 5; do curl -sk --connect-to shop6.weft.localhost:443:127.0.0.1:8443 https://shop6.weft.localhost/slow & done
sleep 0.5; kill -TERM $(pgrep -x weft-router)   # then wait for its /proc/<pid>/stat to read Z
python3 traffic.py 270 50,125,190    # a request every 0.2 s, counted by the minute; tools/e2e/router.sh at those seconds
weft metrics shop6 --minutes 6       # and the router's own: the link of `--full --json`, and data-a/metrics/<project>/
```

`/slow` answers after two seconds. The router before this change, sent SIGTERM half a second in, cut all five (curl's
`000` after 0.5 s). This one logged "weft router stopping: answering what is in flight", answered all five 200 after
2.0 s and exited (its state `Z`) as the last went; with nothing in flight it exited 18 ms after the signal, its drain
and last report taking 1 ms. Nothing answered on :8443 once it had gone, until the next started.

Under traffic, the router restarted at 01:40:09, 01:41:24 and 01:42:29 (each restart refusing two or three requests while
no router listened): the script had answers for 173, 251, 251, 256 and 210 requests from 01:39 to 01:43, and
`weft metrics shop6` read 173, 252, 252, 257 and 211, the uptime check's one a minute beside them from 01:40. The router's own
link answered the same minutes, 173, 252, 252, 257 and 211, read from the server's files: each minute with a restart
holds two lines, one from each router, marked by it (01:40: 39 and 213). Last run 7 December 2026.

### 89. Alerts by email

`tools/e2e/up.sh` starts the SMTP stand-in (`tools/e2e/smtp.mjs`) on :4709, over TLS from the first byte with a
certificate the stack's throwaway authority signed, and gives the control plane `WEFT_SMTP_URL`, `WEFT_ALERTS_FROM` and
`WEFT_SMTP_CA` (decision 0100). Every mail it takes lands in `$WEFT_E2E/mail/<n>.eml`; a file named `refuse-next` there
has it refuse the next one (451). A confirmation mail's body holds its token: read it decoded, never print it.

```sh
$W alerts add ops@example.test          # or the Team page's Alerts tab: "Add an address", "Mail a link"
# the newest mail to it: read with Python's email module (get_payload(decode=True)), its token never printed
curl -s "$LINK" ; printf 'token=%s' "$TOKEN" | curl -s --data-binary @- $CP/alerts/confirm   # GET shows, POST confirms
kill -TERM <srv_a's agent>              # then start it again, after the "went offline" mail
touch $WEFT_E2E/mail/refuse-next        # before it calls again: the "back online" mail is refused once
$W alerts ; $W alerts remove ops@example.test ; $W activity
```

The control plane logged "alerts are mailed through localhost:4709 from alerts@weft.localhost", never the password.
From the CLI, `weft alerts add ops@example.test` mailed "Confirm Weft alerts" with a link to `/alerts/confirm`. Opening
the link answered 200 with `cache-control: no-store` and `referrer-policy: no-referrer` and confirmed nothing (`weft
alerts` still said waiting); its form's POST answered "ops@example.test gets the alerts of the Weft team team_default
from now", and a second POST of the same token 404. The agent sent SIGTERM at 03:12:37 was gone at 03:12:55; the alert
was raised at 03:13:25 and mailed at 03:13:55, "Weft: srv_a went offline", saying why, when, the team, the activity
log's link and how to stop. With `refuse-next` in place the agent started again at 03:14:15: "srv_a is back online after
2 minutes" was refused (the control plane logged it would be tried again, "transient error (451)") and mailed at
03:15:25. MCP's `list_alert_addresses` answered the address with `added_at` and `confirmed_at`. `weft alerts remove`
said "Removed…", then, again, "The team does not name… nothing changed", and `weft activity` had both removals.

The dashboard, on a stack started again on this tree, octocat signed in, at 1280 and 390 px: the Team page's tabs read
"Members, Tokens, Alerts, Activity", its line "…the tokens agents use, where alerts are mailed, and every change made".
The Alerts tab, with no address, opened its form ("Email address", "Mail a link") over "No addresses yet: alerts are only
in the activity log. Add one above, or with `weft alerts add <address>`." Naming ops@example.test answered in 114 ms
"ops@example.test will get alerts once it confirms: a link is on its way, which works for a day.", its row marked
"waiting", "nothing is mailed here until someone opens the link mailed to it and presses Confirm". The link mailed to it
(4.eml), opened in the same browser, said "Mail the alerts of the Weft team team_default to ops@example.test: …";
Confirm said it gets them from now, and the tab then read "ops@example.test, confirmed just now". Remove asked "Stop
mailing ops@example.test?" with the address to type. Nothing scrolled sideways at either width. The agent stopped at
03:24:29 was gone at 03:24:36: "Weft: srv_a went offline" reached ops@example.test at 03:26:04, saying how to stop on the
Alerts tab's link too, and, with the agent started again at 03:26:11, "srv_a is back online after 2 minutes" at
03:26:34. A control plane with no relay (the dashboard's billed one) shows no Alerts tab. Last run 7 December 2026.

### 90. Certificates over ACME

`WEFT_E2E_MEMORY_MB=4096 WEFT_E2E_HTTPS=1 WEFT_E2E_ACME=1 tools/e2e/up.sh` starts the ACME stand-in
(`tools/e2e/acme.mjs`) on :14000, over HTTPS with localhost's certificate from the stack's throwaway authority, and
starts srv_a's router with `WEFT_ACME_DIRECTORY=https://localhost:14000/directory` and `WEFT_ACME_ROOT` set to that
authority's root, which also lets it ask for names under `.localhost`. The control plane answers DNS on :5353 and is
closed to sign-up, so the routing table offers the first team's servers `*.preview.weft.localhost` (decision 0101).
The stand-in writes each order, each check and each certificate to `acme.log`; certificate files hold keys: never print
them.

```sh
rm -f $WEFT_E2E/data-a/acme-account.json; mv $WEFT_E2E/data-a/certs/* elsewhere/   # a server's first start
WEFT_E2E_MEMORY_MB=4096 WEFT_E2E_HTTPS=1 WEFT_E2E_ACME=1 tools/e2e/up.sh; cat $WEFT_E2E/acme.log
curl --noproxy '*' --cacert $WEFT_E2E/ca/ca.pem --resolve main--shop.preview.weft.localhost:8443:127.0.0.1 \
  https://main--shop.preview.weft.localhost:8443/      # and a production host, and another preview
openssl s_client -connect 127.0.0.1:8443 -servername main--shop.preview.weft.localhost </dev/null | openssl x509 -noout -ext subjectAltName
WEFT_E2E_HTTPS=1 WEFT_E2E_ACME=1 tools/e2e/router.sh   # a restart: nothing asked again
```

The first run found the router started while srv_a's agent was not listening yet ("the agent did not answer:
Connection refused"): its wildcard was refused for an hour ("the certificate authority is unavailable: the agent did not
answer") and every preview was issued a certificate of its own by HTTP-01. A router now asks for nothing until its agent
has answered its hello. Run again on a first start: the stand-in made one account, took order 2 for
`*.preview.weft.localhost`, found the value at `_acme-challenge.preview.weft.localhost` (one value there) and issued it,
then one order per production and custom-domain host, each "http-01 ... answered by the router", 12 certificates in
all and none for a preview. `main--shop`, `feature-login--shop` and `feature-x--counter` previews answered 401 (preview
sign-in) over HTTPS and `shop.weft.localhost` 200, each chain checked against the authority (`ssl_verify_result` 0);
the certificate a preview was served named `DNS:*.preview.weft.localhost`, issued by "Weft e2e authority", for 90 days.
The control plane logged the value "published" and "taken down", and TXT at the name was NXDOMAIN afterwards. A
router restart made no order (12 before, 12 after). With the account file changed to say it was made at another
directory and `plain.weft.localhost`'s certificate removed, the restarted router made account 49 at the stand-in in its
place (before this change it went on asking the directory the file named, which is where instant-acme takes a kept
account to), was issued the certificate, and the file, still 0600, now
names the stand-in's directory. Last run 7 December 2026.

### 91. Cloudflare in front

A project behind Cloudflare's proxy should answer on its custom domains to Cloudflare alone, and believe Cloudflare
about who each visitor is (decision 0102). The router trusts 127.0.0.1 as a proxy here, as it trusts an edge server,
so a request's `X-Forwarded-For` sets the address it reached Weft from.

```sh
WEFT_TRUSTED_PROXIES=127.0.0.1/32 tools/e2e/router.sh
weft firewall cloudflare shop on; weft firewall show shop
curl --noproxy '*' -H 'Host: www.shop.example' http://127.0.0.1:8080/                         # reached directly
curl --noproxy '*' -H 'Host: www.shop.example' -H 'X-Forwarded-For: 104.16.0.1' \
  -H 'CF-Connecting-IP: 198.51.100.4' http://127.0.0.1:8080/                                 # through Cloudflare
weft firewall block shop 198.51.100.0/24; weft firewall cloudflare shop off; weft firewall cloudflare shop orange
```

With it on, `firewall show` said "Cloudflare is in front of its custom domains: they answer Cloudflare alone" and
`--json` carried `"cloudflare": true`. www.shop.example answered 403 "www.shop.example is served through Cloudflare."
to a request reached directly and to one forwarded from 203.0.113.9 naming 203.0.113.5 in `CF-Connecting-IP`; from
104.16.0.1 and from 2606:4700::1, both Cloudflare's, it answered the app (200). With 198.51.100.0/24 blocked, a request
from 104.16.0.1 naming 198.51.100.4 got the firewall's 403 "This site does not take requests from your address." and one
naming 203.0.113.5 got 200; on shop.weft.localhost, Weft's own name, the header was not believed (200 from 104.16.0.1
naming 198.51.100.4) and 198.51.100.4 reaching it directly was refused. Off, www.shop.example answered a direct request
200 again; `orange` exited 3 with "`orange` is not on or off". MCP's `set_cloudflare_in_front` turned it on and off,
and `get_firewall` showed it; the activity log has each change as `firewall.cloudflare`.

Then where a domain behind Cloudflare stands, on the stack started with `WEFT_E2E_HTTPS=1` (as flow 85):

```sh
dns '{"name":"www.shopcf.com","a":["104.21.48.1","172.67.150.2"],"aaaa":["2606:4700:3030::6815:3001"]}'
$W domains add shop www.shopcf.com
tools/e2e/cert.sh www.shopcf.com && sleep 21 && $W domains list shop    # and --json, and MCP's list_domains
```

Adding it said "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves no
certificate for it yet (HTTPS at 127.0.0.1 has no certificate for www.shopcf.com yet): Cloudflare's Full (strict) mode
needs one, so turn the proxy off until it is live." and the list gave it `cloudflare`. With its certificate on the
router, 21 s later: "... and production serves a valid certificate for it, as Cloudflare's Full (strict) mode needs.",
`--json` and MCP `status` `cloudflare` with no `status_detail`. The probe named production's own 127.0.0.1, the
address it asked (the feature holds that Cloudflare's are never asked). shop's Domains tab, signed in as octocat, gave it a "Through Cloudflare" badge and the same
sentence above its record, at 1280 and 390 px with nothing scrolling sideways.

The switch in the dashboard, signed in as octocat, driven by Playwright with each step's answer read:

```sh
curl --noproxy '*' --resolve www.shopcf.com:8443:127.0.0.1 --cacert /tmp/weft-e2e/ca/ca.pem https://www.shopcf.com:8443/
```

With Cloudflare not in front, shop's Domains tab said "Cloudflare is not in front of shop yet: its custom domains still
answer every address, so Cloudflare's firewall and cache can be gone around." above the list, beside a "Put Cloudflare in
front" button marked for a person to confirm. Pressing it took the prompt away and `weft firewall show shop --json`
carried `"cloudflare": true`; the Access tab's Cloudflare row read "In front of its custom domains: they answer Cloudflare
alone, and Cloudflare is believed about who each visitor is." with "Take Cloudflare away", and pressing that read "Off:
its custom domains answer every address." and brought the prompt back on the Domains tab. Pressed from the Access tab,
the request above answered 200 (shop v3) before, 403 "www.shopcf.com is served through Cloudflare." 435 ms after
"Put Cloudflare in front", and 200 again 208 ms after "Take Cloudflare away". Both tabs, before and after, at 1280 and
390 px, with nothing scrolling sideways.
Last run 7 December 2026.

### 92. jemalloc, and nothing blocking a request thread

The stack rebuilt from the commit that made jemalloc the allocator of the control plane, agent and router, and
moved the router's reads of its routing table and upstreams, its load report, and the control plane's hashing of an
upload off the threads that answer requests (decision 0103). `tools/e2e/down.sh; WEFT_E2E_MEMORY_MB=4096
tools/e2e/up.sh`, then:

```sh
grep -a -c _rjem_je_malloc target/debug/weft-{router,agent,control-plane}     # each links jemalloc
for i in $(seq 1 30); do r shop.weft.localhost /slow/$i -o /dev/null -w "%{http_code}\n" & done; wait
for i in $(seq 1 12); do r shop.weft.localhost /slow/x$i -o /dev/null & done; sleep 0.8
ss -tn state established | awk '{print $4}' | sort | uniq -c   # in flight, by replica port
```

Then a change to the shop pushed and `$W deploy shop` while a loop asked for shop.weft.localhost every 20 ms and kept
each answer's status and version, twice; a folder (a Procfile, `server.py`, `message.txt`, `public/` with a 4 MB file)
deployed as a new project with `$W deploy folderdemo --folder .` and no bucket; and flow 91 again, with the router
started by `WEFT_TRUSTED_PROXIES=127.0.0.1/32 tools/e2e/router.sh`.

All three binaries held jemalloc's symbols. The 30 slow requests were all answered 200, by four replicas; the 12 in
flight were three on each of the four ports. Through the second deploy, 415 answers, all 200: 152 from v2, then 263
from v3, with no gap between. The folder's deploy said "Uploaded to the control plane.", its build logged "unpacked the
folder uploaded for this deploy: 5 files", and folderdemo.weft.localhost answered with `message.txt` and `/ls` with
"Procfile message.txt public server.py". `load.json` was rewritten each second. Flow 91 read as it did on its own run:
403 to a request not from Cloudflare, 200 from 104.16.0.1 and 2606:4700::1, the block list applied to
`CF-Connecting-IP` on the custom domain alone, 200 again once off, and `orange` refused with exit 3.
Last run 7 December 2026.

### 93. weft.sh's docs

```sh
pnpm --dir web/site build
PORT=4455 node web/site/tests/serve.mjs   # then Playwright's Chrome on /docs, /docs/guide and /docs/self-hosting
pnpm --dir web/site lighthouse
```

Each page at 1280 and 390 px scrolled sideways by 0 px and loaded nothing that failed. Then a reader's walk on a
phone, the pages served in two pieces as the Lighthouse gate serves them: the home page's Docs
went to /docs ("Docs", its quick start beside the guides), "The guide" to /docs/guide ("The Weft guide"), "Firewall
and rate limits" in its list of sections put that heading 24 px from the top, "self-hosting" in its first paragraph
went to /docs/self-hosting ("Self-hosting Weft"), and "quick start" there to /docs#quick-start with the Quick start
heading in view. /docs/self-hosting.md began "# Self-hosting Weft" and linked `/docs/guide.md`, `/docs#quick-start`
and `/docs/guide.md#on-every-push-with-a-comment-on-each-pull-request`; llms.txt listed both guides' Markdown before
the agent skill and the reference. Lighthouse as a phone: performance and accessibility 100 on /docs (LCP 776 ms),
/docs/guide (906 ms) and /docs/self-hosting (757 ms).
Last run 7 December 2026.

### 94. The app SDK

With `up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` and a moto bucket `e2e-weft` on 127.0.0.1:5056
connected, a repository `acme/appsdk` holding the package as npm would be given it (`pnpm pack` in `web/app-sdk`,
13 files) in `vendor/`, a `package.json` that depends on it by `file:` with its lockfile, and a `server.mjs` that
imports `blobs`, `jobs`, `weft` and `WeftError` from `@weftsh/app` and answers `/keep`, `/read`, `/list`, `/remove`,
`/link` (opens a URL from `blobs.url` itself, so it is never printed), `/queue` and `/other` (another project's
blobs), printing each POST it is sent with what `jobs.isFromWeft` said:

```sh
$W projects create appsdk --repo acme/appsdk && $W deploy appsdk && ready appsdk   # `npm install`, then running
r appsdk.weft.localhost '/keep?path=notes/hello.txt&body=hello%20from%20%40weftsh%2Fapp'   # kept, 54 ms
r appsdk.weft.localhost '/read?path=notes/hello.txt'      # hello from @weftsh/app
r appsdk.weft.localhost '/list?prefix=reports/'           # reports/june.csv 3, reports/may.csv 5
r appsdk.weft.localhost '/queue?path=/api/email&payload=%7B%22to%22%3A%22ada%22%7D'   # waiting, then done
r appsdk.weft.localhost /api/email -X POST -H 'authorization: Bearer wak1.team_default.appsdk.production.Zm9yZ2Vk'   # 401
```

Each blob call answered through the router in 10 to 54 ms: kept, read back, `reports/june.csv 3, reports/may.csv 5`
under `reports/`, `200 hello from @weftsh/app` from the link the SDK made, removed, then `reports/june.csv 3` alone and
"no such file" for the one removed. `weft blobs list appsdk` listed the same two files, and boto3 found them at
`weft/blobs/prj_…/notes/hello.txt` (22 bytes, `text/plain`) and `.../reports/june.csv`. `/other` was refused: "WeftError
403 forbidden: an app's key (WEFT_TOKEN) is appsdk's: it may not act for another project". A job the app queued for
`/api/email` was done after one delivery ("answered 200 in 7 ms"), the app printing `job /api/email by Weft attempt 1
{"to":"ada"}`; one queued with a 5 s delay was delivered 5 s later. A POST with a made-up app key, and one with no
key, were answered 401 "not Weft's" and printed as refused. With the bucket disconnected, keeping and reading a file
threw "WeftError 409 conflict: blobs live in the team's own bucket, and none is connected: connect one with `weft storage
connect`"; reconnected, the file read back. No log of the stack, nor `weft logs appsdk`, held `X-Amz-Signature`,
`X-Amz-Credential` or `wak1.`. Under Bun 1.4.4, the package's own sources with the operator's token in `WEFT_TOKEN`
kept, read, listed, removed (`get` then answering `null`) and queued, and a climbing path was refused as a `WeftError`
400 `invalid_input`. Last run 7 December 2026; on 22 December 2026, with the package named `@weftsh/app`, all of it again
but the delayed job, the disconnected bucket and Bun.

### 95. Image and page caches in the team's bucket

With `up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` and a moto bucket `e2e-weft` on 127.0.0.1:5056
connected (prefix `weft/`), a static `site` with a photo and vercel.json's `images` sizes, and `nxcache`, a Next.js 15.5.7
app whose home page shows `/photo.png` through `next/image` and whose `/isr` page (`revalidate = 5`) prints when it was
rendered:

```sh
$W projects create nxcache --repo acme/nxcache && $W deploy nxcache && ready nxcache
r site.weft.localhost '/_vercel/image?url=/photo.png&w=64&q=75' -H 'Accept: image/webp'   # 200 image/webp, 160 B
r nxcache.weft.localhost '/_next/image?url=%2Fphoto.png&w=64&q=75' -H 'Accept: image/webp' -D -   # MISS, then HIT
r nxcache.weft.localhost /isr     # the build's render (10:03:49), then, 5 s on, a new one (10:04:13)
tools/e2e/down.sh; rm -rf /tmp/weft-e2e/data-a; tools/e2e/up.sh   # a server that lost its disk
```

A minute after the requests, both logs said "keeps its cached images and pages in the team's bucket, for any server that
takes it", and boto3 found the router's image at `weft/image-cache/prj_…/rev_…/router/sha256-….webp` (160 bytes),
Next.js's at `.../next/<key>/60.<expiry>.<etag>.webp` (76 bytes), and `weft/isr/prj_…/rev_…/app/isr.html`, `isr.meta` and
`isr.rsc` (4414, 118 and 2907 bytes), each listed in its area's `manifest.json` with its size and time; none of the
pages the build had prerendered. Started again on an empty data folder, nxcache's log said "took the build from the
team's bucket: nothing was cloned or built", then "took its caches from the team's bucket: 4 files", and site's "1 file",
12 s after the stack went down; the router's image was in `data-a/image-cache/` before any request, and answered 200 with
the same 160 bytes. Next.js answered its image `STALE`: from the restored file, whose 60 s had run out (a missing one is
`MISS`). The bucket then still kept the images Next.js had replaced, because only files a server had seen in a pass were
removed; files put back now count as seen (`a_server_that_took_the_caches_removes_from_the_bucket_what_its_app_then_removes`).
With the agent rebuilt, wiped and started again: "took its caches from the team's bucket: 5 files", and the first answer
of `/isr`, a second later, was the page rendered at 10:07:46 on the server before the wipe (`STALE`, so rendered again
behind it), not the build's. After an image request and the next pass, the bucket kept one image, the one Next.js had just
made, beside the three page files. No log of the stack, nor `weft logs` of either, held `X-Amz-Signature`,
`X-Amz-Credential` or `wak1.`. Last run 7 December 2026.

### 96. Apps and builds under gVisor

With `up.sh`'s stack running `front`, `shop` and `site` in runc, all three in one private network (flow 144), and
gVisor's own `runsc` release on the agent's `PATH` (Ubuntu 26.04's package crashes, decision 0107):

```sh
pid=$(pgrep -x weft-agent); kill -TERM $pid    # wait for its state to reach Z
# the agent's own environment, with WEFT_RUNTIME=gvisor added, started again
r front.weft.localhost / ; r site.weft.localhost /                      # 200, 200
runsc --root /tmp/weft-e2e/data-a/gvisor/state list                     # shop's and front's productions running
runsc --root /tmp/weft-e2e/data-a/gvisor/state exec <shop> node -e '...'   # what it reaches: below
$W deploy shop && ready shop                                            # built under gVisor
```

Its first lines said "apps run in containers, each held to its limits" with `engine="gVisor (runsc)"`, "frozen apps are
stopped, and started afresh when woken" with `error="gVisor cannot checkpoint an app on a network it was handed, as
each app's own network is"`, and "builds run in containers, each command held to its limits", under gVisor too: on runsc 20261207.2 its
default platform, systrap, ran here. It took the runc apps over (`runc list` was empty afterwards). Inside `shop`'s
container the kernel was gVisor's 4.19.0 and the uid 65534; its own port answered, and `front`'s port, the router
(8080), the control plane (4700) and Postgres (55432) were refused; `/etc/hosts` named `front.internal`,
`shop.internal` and `site.internal`, and `front.internal` and `site.internal` answered 200 from `shop`, as
`shop.internal` and `site.internal` did from `front`. The deploy ran `npm install` under gVisor (834 ms), the new
revision ran and the old one was gone, `runsc list` on `gvisor-builds` was empty, and `front` reached the new `shop`.

An agent that is not root, on a control plane in memory (:4790), as a user of its own with its router (:8090):

```sh
useradd -m wefttry       # the agent, its router and the data in /tmp/wg are its; the binaries are copied where it reads them
setpriv --reuid wefttry --regid wefttry --init-groups env WEFT_DATA_DIR=/tmp/wg WEFT_RUNTIME=gvisor ... weft-agent
$W projects create shop --repo acme/shop && $W projects create front --repo acme/front
$W networks create shopnet && $W networks add shopnet shop front
$W deploy shop && $W deploy front
curl -H 'Host: shop.weft.localhost' 127.0.0.1:8090/ ; curl -H 'Host: front.weft.localhost' 127.0.0.1:8090/   # 200, 200
setpriv --reuid wefttry ... runsc --root /tmp/wg/gvisor/state exec <app> node -e '...'   # what it reaches
```

It said "apps run in containers, isolated but held to no limits: the agent is not root" with `engine="gVisor (runsc)"`
and `error="the server's cgroups are not cgroup v2, where a cgroup can be handed to a user"`. Inside each app its own port answered,
and the other app's port, the control plane, the router, the git stand-in (4701) and Postgres were refused;
`shop.internal` and `front.internal` answered 200 from both. The app ran as uid 0 of its namespace with no
capabilities and `/etc` read-only, and a file it wrote in its build was `wefttry`'s on the server; pasta and runsc
ran as `wefttry`. Last run 10 December 2026.

### 97. A server Weft makes is locked down

With `tools/e2e/cloud.mjs` on :4792 and a control plane in memory on :4790 pointed at it (`WEFT_HETZNER_API_URL`),
the stand-in keeping the user data each server is made with (`GET /stand-in/servers/<id>/user-data`, which holds the
agent's token: kept in a file only root reads, never printed):

```sh
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 1
$W servers create hetzner && $W servers list          # srv_… provisioning, hetzner fsn1
curl -H 'Authorization: Bearer e2e-hetzner' http://127.0.0.1:4792/stand-in/servers/1/user-data > user-data
$W servers connect 192.0.2.10 && $W servers install-script <id> --json > connected.json   # for comparison
```

The user data (17,539 bytes) named `table inet weft_lockdown` four times. Its lines from the app ports' rules up to the
firewall's unit (75 lines, nothing secret in them) ran with the router's ports at 80 and 443, as root, in a network
namespace joined to the machine by a virtual cable, with tmpfs over `/etc/weft`, `/etc/ssh/sshd_config.d`,
`/etc/apt/apt.conf.d` and `/etc/sysctl.d` in a mount namespace of its own, and `apt-get`, `systemctl` and `sysctl`
standing in to record what they were asked; then `nft -f /etc/weft/firewall.nft`, as the firewall's unit runs it. Both
tables, `weft` and `weft_lockdown`, loaded. With listeners on 22, 80, 443, 25000, 5432 and 9100 in the namespace, from
outside 22, 80 and 443 answered and the other three did not; 25000 answered on the namespace's own loopback, as the
router reaches an app. `sshd -T`, reading the machine's own `sshd_config` with the drop-in, said `passwordauthentication
no`, `kbdinteractiveauthentication no`, `permitrootlogin without-password`, `maxauthtries 3` and `allowtcpforwarding no`;
`sshd -t` had passed, so `systemctl try-reload-or-restart ssh.service` was asked. `apt-config dump` read
`Unattended-Upgrade "1"` and `Automatic-Reboot "false"`. Also asked: `apt-get install -y -qq unattended-upgrades`,
`sysctl -q -p /etc/sysctl.d/60-weft.conf` and `systemctl start --no-block apt-daily.service apt-daily-upgrade.service`.
The machine's own `sshd_config.d` and `sysctl.d` were as before. The connected server's script named none of the
lockdown's files or `WEFT_LOCKDOWN`, and `weft_lockdown` only in `weft-uninstall`, which deletes the table. Last run 7
December 2026.

### 98. A change to a variable deploys again what runs

With `shop` created and `GREETING` set before anything was deployed ("It applies from the next deploy."), production
and the preview of `feature/login` deployed, and a bypass token in a file only root reads:

```sh
$W env set shop GREETING "hello again"                    # both environments, each deployed again
r shop.weft.localhost /cart                               # "greeting=hello again", 6.9 s after the set
$W env set shop GREETING bonjour --environment preview    # the preview alone
$W env set shop GREETING hola --environment production --no-redeploy   # no deployment: production still "hello again"
$W env set shop API_URL https://api.example.com --dry-run # lists both deploys, makes none, sets nothing
$W env set shop LEVEL 3 --environment production --json   # redeploys: production, main at its commit, the new id
$W env unset shop GREETING                                # both deployed again: "greeting=undefined"
$W deploy rdfolder --folder ./folder && $W env set rdfolder X y   # kept, with why
```

Each answer named the deploys it made, `production: main at 2c7cd5c282e0, https://shop.weft.localhost` and `preview:
feature/login at 1d74b0e390c4, …`, and the deployment count went 2, 4, 5, 5, 5, 6, 8 through the steps above; the
preview answered through its bypass token with each value it was given. The folder's project said "Production was
deployed without a commit (from a folder, say), so it cannot be built again from here: deploy it again to take the new
values" and made no deployment; the first run printed it starting in lower case on a line of its own, which is fixed.
In Chrome, signed in as octocat through the GitHub stand-in, the Variables tab set `THEME` for both environments and
said "Set THEME for production and previews. Deploying production and the preview of feature/login again so they take
it." in 87 ms at 1280 px and 95 ms at 390 px, with nothing scrolling sideways and no failed request; the row's
"Production does not have it yet" was true until production's new deploy, made after the variable, was live. `weft
mcp`'s `set_env` and `unset_env` take `no_redeploy`; a `set_env` dry run listed both deploys, and `unset_env` with
`no_redeploy` removed the variable and made no deployment. Last run 7 December 2026.

### 99. The API answers as its OpenAPI document says

A control plane started by hand (`WEFT_TOKEN=... WEFT_LISTEN=127.0.0.1:4790 target/debug/weft-control-plane`, data in
memory), and each answer checked with Python's `jsonschema` (Draft 2020-12, as OpenAPI 3.1 has it) against the
document the control plane served, not with the contracts crate's own checker:

```sh
curl -sD- http://127.0.0.1:4790/v1/openapi.json -o served.json   # no token: 200, application/json, max-age=300
cmp served.json docs/openapi.json                                # the same 271,451 bytes
python3 -c 'import json, openapi_spec_validator as v; v.validate(json.load(open("served.json")))'   # valid 3.1.0
```

Then 31 calls with the operator's token, each answer held to the schema the document gives its operation and status:
`projects.create` (201) through `get`, `update`, `env.set` (and a dry run), `env.list`, `env.unset`,
`deployments.create` as a dry run (200, the plan) and for real (202), `deployments.list`, `domains.add` and `list`,
`bypass.create` and `list`, `access.show`, `firewall.block` and `show`, `metrics.get`, `uptime.get`, `logs.get`,
`servers.connect` (201) and `list`, `tokens.create` and `list`, `auth.whoami`, `activity.list`, `members.list`,
`storage.show`, and two refusals: `projects.get` of a project that is not there (404) and `projects.create` with a name
that cannot be one (400), each an `ApiError`. All 31 fit. Two calls first sent inputs the operation does not take
(`cidr` for `range`, `name` and `address` for `host`) and were refused with 400 and an `ApiError` that fits; with the
inputs the document names, both succeeded. Last run 7 December 2026.

### 100. What the control plane reaches

A stand-in that answers every request with a 302 to a second port, which logs what reaches it, and a control plane
started by hand on 127.0.0.1:4790 (data in memory) with `WEFT_STRIPE_API` and `WEFT_VERCEL_API_URL` pointed at the
stand-in, the Stripe settings the stand-in values of the tests (decision 0111):

```sh
target/debug/weft-control-plane   # "billing is on, but Stripe could not be reached to check WEFT_STRIPE_PRICE: Stripe answered 302"
VERCEL_TOKEN=... weft import vercel shop   # exit 7: "Vercel: the host could not be reached: Vercel answered 302"
```

The second port's log stayed empty: no request followed the redirect. Then a throwaway `sshd` on 127.0.0.1:2224 that
lets root in by key, and a control plane without `WEFT_SSH_PRIVATE_ADDRESSES`:

```sh
weft --json servers connect 127.0.0.1 --port 2224 --user root   # its public key put in the sshd's authorized keys
weft servers install srv_51p2gza36petgeax   # exit 7: "could not reach the server over SSH: 127.0.0.1:2224: not at a public address"
```

The sshd logged no connection. The same with the control plane restarted with `WEFT_SSH_PRIVATE_ADDRESSES=1` (a new
server, since its data was in memory): the sshd logged the connection and accepted the key, and `install` exited 6,
"this server cannot run Weft yet: systemd is not running", as on this machine in flow 11.

Last, a control plane on its own database in the e2e stack's Postgres, its URL holding a password, with alerts mailed
through a relay whose URL holds another (a `/` and an `@` in it), Weft's names in Cloudflare with a token, GitHub's
and Hetzner's APIs and the resolver pointed at the stand-ins, and Web Risk and PostHog turned on. As it started it
logged:

```
the control plane reaches out to:
  127.0.0.1:55432: what it keeps (WEFT_DATABASE_URL)
  127.0.0.1:4701: GitHub's API: who signed in, Weft's GitHub App, pull request comments
  api.digitalocean.com:443: servers in a team's DigitalOcean account
  127.0.0.1:4702: servers in a team's Hetzner account
  api.vultr.com:443: servers in a team's Vultr account
  api.vercel.com:443: projects imported from Vercel
  127.0.0.1:4798: Weft's names in Cloudflare
  127.0.0.1:4709: alerts by email (WEFT_SMTP_URL)
  webrisk.googleapis.com:443: apps' addresses checked with Web Risk
  127.0.0.1:4797: product analytics in PostHog
  127.0.0.1:5354: custom domains looked up (WEFT_DOMAIN_RESOLVER)
and the addresses teams name, directly and never through a proxy:
  their buckets' endpoints, at public addresses only
  ...
```

`grep -c` found neither password (the relay's as written or percent-encoded), the Cloudflare token, the operator's
token nor the secret key anywhere in what it wrote. Last run 7 December 2026.

### 101. The router moves to the next release

The e2e stack up (`WEFT_E2E_HTTPS=1`), its router stopped and started again from a releases folder as systemd starts
it, with the stack's own settings: `releases/1.0.1` and `releases/1.0.2` each a copy of `target/debug/weft-router`,
`current` leading to 1.0.1 (decision 0115):

```sh
WEFT_DATA_DIR=/tmp/weft-e2e/data-a WEFT_ROUTER_LISTEN=127.0.0.1:8080 WEFT_ROUTER_TLS_LISTEN=127.0.0.1:8443 ...   releases/current/weft-router &
python3 load.py 14 shop.weft.localhost site.weft.localhost appsdk.weft.localhost &   # four visitors, Connection: close
sleep 4; ln -sfn 1.0.2 releases/current.next && mv -T releases/current.next releases/current
```

The load answered 17,309 requests with 200 and refused none. The router said "the release changed: handing over to
its router" with `path=releases/1.0.2/weft-router`, then, from the new process, "weft router serving in place of the
router before it", and the old one "weft router handed over: answering what is in flight" with `pid=31580` before it
went. `ss` showed :8080 and :8443 held by 31580, running `releases/1.0.2/weft-router`. `load.json`'s minute counted 17,315 requests: the load and six
readiness and uptime checks, so the requests on either side of the handover were counted once each.

Then `current` led to 1.0.3, whose router is a script that exits 1: "the next router did not take over: this one serves
on" with `path=releases/1.0.3/weft-router error="it exited: exit status: 1"`, and shop still answered 200 from
31580 on 1.0.2. Back to 1.0.1 under two visitors' load, as a halted rollout points `current` at `previous`: 11,452 answered and none refused, and 1.0.1's
router held both sockets. A preview frozen before all this (`feature-login--shop`) woke for a bypass token through
that router, two handovers on, so the agent took its wakes; the token was revoked after.

The first run of the handover test found a visitor refused in about 20,000: hyper closes at once a connection it has
taken but not yet read a request from when told to stop, so a connection the old router took just before stopping
was closed under its request. A connection taken but not yet asked anything now has half the drain for its request
(`bins/router/src/serving.rs`), with a test that fails without it. Last run 7 December 2026.

### 102. Upgrading from the releases before

The e2e stack can stay up: the upgrade test has its own ports and folders (decision 0116).

```sh
tools/upgrade-test.sh 07d2d2e 2ebeafb   # N-2 (migrations to 0057, no router handover), N-1 (the handover), N: this tree
tools/upgrade-test.sh 2ebeafb           # N-1 to N, its router handing over
```

The first run built 0.0.1 from 07d2d2e, 0.0.2 from 2ebeafb and 0.0.3 from this tree, each with the test's release key
built in, published them (archive, `SHA256SUMS`, its signature) on :4762, and installed 0.0.1: a control plane on a
throwaway Postgres on :4760, and an agent and a router started from `releases/current`. 0.0.1's CLI deployed a static
site and a Procfile app, built and run in runc's containers, and four visitors asked for them from then on. For each
upgrade, the new control plane started on :4761 and migrated the database (to 0060 on 0.0.2); the old one listed
projects, created one, and started again on the migrated database; then the new one took :4760 and named its own
release. The releases server logged the agent fetching `SHA256SUMS`, its signature and the archive of 0.0.2, then of
0.0.3; the agent said `took a release: stopping for it to start, the apps keep serving version="0.0.2"`, came back from it ("this
agent takes the releases Weft signs"), and was online at 0.0.2 by `weft servers list`; the same for 0.0.3. Each
upgrade took 28 s, the control planes' starts included.
The router stayed at 0.0.1 throughout, as a router from before decision 0115 does until it next starts, and served
the routes 0.0.2's and 0.0.3's agents wrote. On 0.0.3, a new commit of the app was deployed and its new answer
served. 34,367 visitors to each app were answered by it, and none was not.

From 2ebeafb alone, the router handed over too: "weft router serving in place of the router before it", the old one
"weft router handed over" with `pid=25348`, 0.0.2's router holding :8160; 16,802 and 16,804 visitors answered, none not.

The first run did not build 2ebeafb: one target folder for two source folders let cargo take 07d2d2e's `weft-domain`
for 2ebeafb's (CLAUDE.md, Known fixes); every release is now built from one folder. Last run 7 December 2026.

### 104. pnpm from 12

The conformance corpus (decision 0131) found every build on pnpm 12, the registry's latest, failing: "Could not download
the pnpm 12.26.0 binary: EROFS: read-only file system". pnpm from 12 is a program per kind of server, in a package of its
own that pnpm's install script puts in place of the `pnpm` package's placeholders; Weft runs no package's scripts, so
the placeholders tried to download it into the toolchain's folder, which a build's container mounts read-only. The
agent now fetches that package itself (decision 0090). acme/pnpm12 asks for Node `22.x` and `pnpm@12.26.0`; its build
writes what it ran on, and its server answers with that and what `pnpm --version` and `pn --version` say.

```sh
$W projects create pnpm12 --repo acme/pnpm12 && $W deploy pnpm12 && ready pnpm12
$W logs pnpm12 | grep -E 'pnpm 12|Done in'   # pnpm 12.26.0, fetched from registry.npmjs.org; Done in 14ms using pnpm v12.26.0
r pnpm12.weft.localhost /    # built on v22.23.5 with pnpm/12.26.0 ...; running on v22.23.5, pnpm 12.26.0, pn 12.26.0
$W run pnpm12 "pnpm --version && pnpx --version"   # 12.26.0, 12.26.0
```

In `data-a/toolchains/pnpm/12.26.0`, `package/pnpm`, `pn`, `pnpx` and `pnx` are one file with
`package/node_modules/@pnpm/exe.linux-x64/pnpm` (one inode, five links), a 61 MB x86-64 ELF executable. Then the
folder was made as a server kept it before: `package/node_modules` removed and the four programs replaced with
placeholders that fail. The next deploy's log said "pnpm 12.26.0, fetched from registry.npmjs.org", not "kept on this
server", and the build passed; the deploy after it said "kept on this server". Last run 8 December 2026.

### 105. A package manager a command runs

The conformance corpus found four monorepo app folders failing with "sh: 1: pnpm: not found": each one's `vercel.json`
runs pnpm, but the folder, deployed on its own, has neither pnpm's lockfile (at the repository's root) nor
`packageManager`, so Weft gave it npm alone. Vercel's build image has every manager. The manager a deploy's commands run
first is now provided at its latest (decision 0090). acme/monoapp has a `package.json` naming no manager and a
`vercel.json` whose install and build commands run pnpm; its build writes the user agent it ran under.

```sh
$W projects create monoapp --repo acme/monoapp && $W deploy monoapp && ready monoapp
$W deployments list monoapp | grep 'runs on'   # runs on Node 26.14.0 with pnpm 12.26.0
$W logs monoapp | grep -E 'pnpm|Done in'       # pnpm 12.26.0, kept on this server; $ pnpm install; Done in 28ms using pnpm v12.26.0
r monoapp.weft.localhost /                      # built with pnpm/12.26.0 npm/? node/? linux x64
```

Last run 8 December 2026, with pnpm 12.26.0 already kept on srv_a by flow 104.

### 106. An agent that is not root, through the runtime service

What a server Weft installs will run (decision 0132): the agent as a user of its own, and apps in containers that
the root runtime service makes for it, so they are held to their limits and can be snapshotted. Here, by hand: the
service as root (`weft-agent runtime`, with `WEFT_DATA_DIR`, `WEFT_RUNTIME_HOME` and `WEFT_RUNTIME_SOCKET` naming
folders under `/tmp/weft-rs`), an in-memory control plane on :4790, and the agent and the router as `ubuntu`, the
agent with the same `WEFT_RUNTIME_SOCKET`. acme/hello is a Procfile app (`web: node server.js`) whose answer counts
the requests it has had.

```sh
# the service: "apps run in containers, each held to its limits"; "frozen apps are stopped, and started afresh when
#   woken", error="runc runs here without CAP_SYS_RESOURCE, which CRIU needs" (this sandbox's root); "answering the agent"
#   path=/tmp/weft-rs/data socket=/tmp/weft-rs/run/socket, a socket only ubuntu may open (srw------- ubuntu)
# the agent: "apps run in the runtime service, and apps from an image in the agent's own" socket=/tmp/weft-rs/run/socket
$W projects create hello --repo acme/hello && $W deploy hello && ready hello
r hello.weft.localhost /    # hello from the runtime service, hit 1
runc --root /tmp/weft-rs/home/containers/state list   # prj_….rev_….web running, owner root
runc --root /tmp/weft-rs/data/containers/state list   # nothing: the agent's own runtime runs no app
# the app's process is ubuntu's, in /weft/<id> of every hierarchy: memory.limit_in_bytes 536870912, pids.max 1024
$W projects update hello --freeze-production 1   # 50 s later the service's container is gone
r hello.weft.localhost /    # hello from the runtime service, hit 1: woken in 139 ms, started afresh in the service
# the agent stopped (SIGTERM) and started again: the app's pid unchanged, and the next answer "hit 3"
```

The agent had nothing of its own to stop: its runtime found the app in the service as it started and left it there.
A pin of a build the service mounted was left behind when the container was deleted with runc directly; the service,
started again, took it away (no mount under `/tmp/weft-rs` afterwards). The first deploy failed with git's "dubious
ownership" because the test repository was root's, which `ubuntu` may not read as its own: chowned, it built. Last run
8 December 2026, without snapshots, which this sandbox's root cannot take.

Then the service following the agent's releases, as `weft-runtime.service` runs it: `0.0.1`, `0.0.2` and `0.0.3` of
this tree built with a throwaway release key, published as the Release workflow publishes them and served on :8097;
the service started from its own copy, `/tmp/weft-rs/programs/0.0.1/weft-agent` (root's), by a loop that starts it
again two seconds after it exits, as `Restart=always` does, with `WEFT_RUNTIME_PROGRAMS` and `WEFT_RELEASES` naming
them.

```sh
runuser -u ubuntu -- ln -sfn 0.0.2 /tmp/weft-rs/data/releases/current   # what the agent's move leaves, and all the service reads
# 45 s later: moving to the release the agent runs version="0.0.2", "service exited 0", weft runtime service version="0.0.2"
ls /tmp/weft-rs/programs   # 0.0.2 current: root's, 0755, the agent's program alone, 0.0.1's copy gone
r hello.weft.localhost /   # hello from the runtime service, hit 2: the same container, pid 29676
# the link back to 0.0.2 once the service ran 0.0.3: a minute later it still ran 0.0.3
# 0.0.4 signed with another key: cannot move to the release the agent runs version="0.0.4" error=".../SHA256SUMS is not
#   signed with Weft's release key", and the service stayed on 0.0.3
```

The first move showed a fault: in the two seconds the service was gone, the agent read "no processes" from it and
tried twice to start the app again ("the runtime service ... did not answer: Connection refused"). Nothing came of it,
since the service was not there to take the start, and a start of a running app with the same spec does nothing; but an
agent that takes a restart for its apps stopping is wrong. The agent's calls now wait for the service to answer again,
15 s at most, and the service, about to exit, waits for the calls under way. Moved to 0.0.3 the same way, the agent
said nothing at all, and the app answered "hit 4".

### 107. An app in a folder of a workspace

The conformance corpus found a monorepo's app failing on npm (`solutions/testing/apps/main-site`): an app folder deployed
on its own has no lockfile or `packageManager` of its own, its workspace has them at its top, and Weft read only the
folder, so it ran `npm install`, which cannot install a `workspace:` dependency. The detector now reads each folder above
the app up to the repository's top, as Vercel reads a monorepo, and takes the first that names a manager. acme/workspace is
a pnpm workspace: its root `package.json` names `pnpm@12.26.0`, `apps/web` depends on `packages/greeting` through
`workspace:*`, and its build writes the user agent it ran under.

```sh
$W projects create workspace --repo acme/workspace --root-directory apps/web && $W deploy workspace && ready workspace
# before the fix: failed, "$ npm install", "npm error Unsupported URL Type "workspace:": workspace:*"
$W deployments list workspace | grep 'runs'   # runs: a web process, `pnpm run start`; runs on Node 26.14.0 with pnpm 12.26.0
$W logs workspace | grep -E 'pnpm|Done in'    # pnpm 12.26.0, kept on this server; $ pnpm install; Done in 43ms using pnpm v12.26.0
r workspace.weft.localhost /                   # hello from a workspace package; built with pnpm/12.26.0 npm/? node/? linux x64
```

Last run 8 December 2026: the first deploy with the agent before the fix, the second with it.

### 108. Which pnpm, by its lockfile

The conformance corpus found 61 of its 96 folders failing with pnpm 12's "Run pnpm approve-builds": they have a pnpm
lockfile and no `packageManager`, so Weft took the registry's latest pnpm, which stops at any dependency's build script
nobody approved, where Vercel takes the pnpm major the lockfile's version asks for (pnpm 10 for '9.0'), which skips such
scripts with a warning. acme/pnpmlock has a `pnpm-lock.yaml` written by pnpm 10.28.0 ('9.0'), no `packageManager`, and
esbuild 0.24.2, whose install script is one nobody approved; its build writes the user agent it ran under.

```sh
$W projects create pnpmlock --repo acme/pnpmlock && $W deploy pnpmlock && ready pnpmlock
# before the fix: failed, "pnpm 12.26.0, kept on this server", "Error: ERR_PNPM_IGNORED_BUILDS", "Ignored build scripts: esbuild@0.24.2"
$W deployments list pnpmlock | grep 'runs on'   # runs on Node 26.14.0 with pnpm 10.34.9
$W logs pnpmlock | grep -E 'pnpm 10|Ignored|Done in'   # pnpm 10.34.9, fetched from registry.npmjs.org; Ignored build scripts: esbuild@0.24.2.; Done in 991ms using pnpm v10.34.9
r pnpmlock.weft.localhost /                      # built with pnpm/10.34.9 npm/? node/v26.14.0 linux x64; esbuild 0.24.2
$W deploy workspace && ready workspace && $W deployments list workspace | grep 'runs on'   # packageManager wins: pnpm 12.26.0
```

Last run 8 December 2026: the first deploy with the agent before the fix, the second with it.

### 109. A server made for Vercel, with no start script

The conformance corpus answered 404 at the root of Vercel's server examples (run 48047012552: `starter/fastify`, `elysia`,
`express-bun`, `hono-bun`): with no `start` script Weft read a plain Node project and had nothing to serve. Weft now
runs the first entry that imports the framework through its server host (decision 0133). acme/vexpress depends on
Express 5 and has `src/index.ts`, which exports its app, with `public/logo.txt` beside it; acme/vhono's `src/index.ts`
exports a Hono app; acme/vlisten's `index.js` calls `app.listen(3000)` and exports nothing; acme/vplain has no
dependencies and a `server.js` that listens on 3000. None has a `start` script, a lockfile or a config file.
acme/vlink is Express with `.weft` committed as a link to `/tmp/weft-symlink-probe/hostdir`, an empty folder.

```sh
for n in vexpress vhono vlisten vplain; do $W projects create $n --repo acme/$n && $W deploy $n; done
for n in vexpress vhono vlisten vplain; do ready $n; done
# runs: a web process, `node .weft/server-host.mjs src/index.ts` (vexpress, vhono), `... index.js` (vlisten), `... server.js` (vplain)
r vexpress.weft.localhost /          # Hello from Express in TypeScript
r vexpress.weft.localhost /logo.txt  # a file from public
r vexpress.weft.localhost /api/who   # {"path":"/api/who","port":"27470","since":true}: the app sees the port Weft gave it
r vhono.weft.localhost /api/weft     # {"hello":"weft"}
r vlisten.weft.localhost /           # Hello from an Express app that listens on 3000
r vplain.weft.localhost /some/path   # Hello from a plain server at /some/path
$W projects create vlink --repo acme/vlink && $W deploy vlink && ready vlink
# failed: built, but could not write the server host: .weft/server-host.mjs: a part of it is a link or a file
ls -A /tmp/weft-symlink-probe/hostdir   # nothing: the host was not written where the link led
```

Last run 8 December 2026, on Node 26 from nodejs.org and Express and Hono from the npm registry, the agent given 8192 MB
(the stack's 4096 MB was full of earlier flows' productions).

### 110. A server made for Vercel that asks for Bun

Decision 0134. acme/vbun is Elysia with `src/index.ts`, which only calls `.listen(3000)` (Elysia's `listen` is
`Bun.serve`), a `vercel.json` of `{ "bunVersion": "1.x" }`, and no lockfile, so npm installs it. acme/vbunnode is
Express with `engines.node` `22.x` in its `package.json` and the same `vercel.json`.

```sh
$W projects create vbun --repo acme/vbun && $W deploy vbun && ready vbun
$W deployments list vbun
# runs: a web process, `bun .weft/server-host.mjs src/index.ts`
# runs on Node 26.14.0 with npm and Bun 1.4.5
r vbun.weft.localhost /          # Hello from Elysia on Bun 1.4.5
r vbun.weft.localhost /api/who   # {"path":"/api/who","bun":"1.4.5","port":"25123"}: it listens on Weft's port, not 3000
ls /tmp/weft-e2e/data-a/toolchains/bun   # 1.4.5, fetched from the npm registry and kept
ps -eo user,args | grep 'bun .weft'      # nobody bun .weft/server-host.mjs src/index.ts
$W projects create vbunnode --repo acme/vbunnode && $W deploy vbunnode && ready vbunnode
$W deployments list vbunnode
# warning: vercel.json: bunVersion: `engines.node` in package.json names Node, so the app runs on Node, as on Vercel
# runs on Node 22.23.5 with npm
r vbunnode.weft.localhost /      # Hello from Express on Node v22.23.5
```

Last run 8 December 2026, on the stack restarted on this build, with Bun from the npm registry (`@oven/bun-linux-x64`,
checked against its integrity); the four apps of flow 109 still answered as before.

### 111. A Nitro server

Vercel's `nitro-bun` example answered 404 at the root in the conformance corpus: Weft had no Nitro preset, read a plain
project and served nothing. acme/vnitro has `nitropack` 2.14.0, a `build` script of `nitro build`, a `nitro.config.ts`,
`routes/index.ts` and `routes/api/who.ts`, and `public/hello.txt`; no lockfile, so npm installs it. acme/vnitrobun is the
same with a `vercel.json` of `{ "bunVersion": "1.x" }`.

```sh
for n in vnitro vnitrobun; do $W projects create $n --repo acme/$n && $W deploy $n; done
for n in vnitro vnitrobun; do ready $n; done
$W deployments list vnitro      # runs: Nitro's server, `node .output/server/index.mjs`; runs on Node 26.14.0 with npm
$W deployments list vnitrobun   # runs: Nitro's server, `bun .output/server/index.mjs`; runs on Node 26.14.0 with npm and Bun 1.4.5
$W logs vnitrobun | grep nitro  # > nitro build; Building Nitro Server (preset: node-server ...); Nitro Server built
r vnitro.weft.localhost /             # Hello from Nitro on Node v26.14.0
r vnitrobun.weft.localhost /          # Hello from Nitro on Bun 1.4.5
r vnitrobun.weft.localhost /api/who   # {"path":"/api/who","bun":"1.4.5","port":"23626"}
r vnitrobun.weft.localhost /hello.txt # from Nitro's public folder
ps -eo user,args | grep '.output/server'   # nobody node .output/server/index.mjs; nobody bun .output/server/index.mjs
```

Last run 8 December 2026, on the stack restarted on this build, with nitropack from the npm registry: each built in about
12 s, the preview of each answered 401, and flows 109 and 110's apps still answered.

### 112. Functions in api/

A project made for Vercel keeps its server code in `api/` (decision 0135). Before this, acme/vapi (`index.html` and
`api/hello.js`) deployed as files: `/api/hello` answered 404 and `/api/hello.js` answered the function's source. acme/vapi
now also has `api/users/[id].ts` importing `api/_lib/shout.ts`, `api/cookie.js` (cookies, `res.status`, `res.redirect`),
`api/echo.mjs` (`req.body`), `api/web.mjs` (`GET` and `POST` exports), `api/slow.js` (never answers) and a `vercel.json`
with a rewrite `/u/:id` to `/api/users/:id?from=u` and `maxDuration: 1` for `api/slow.js`. acme/vviteapi is a Vite site
(`vite build`) whose page fetches `api/time.ts`; acme/vexpapi is an Express server made for Vercel (`src/index.ts`) with
`api/hello.js` beside it.

```sh
r vapi.weft.localhost /api/hello.js   # before the deploy, its old build, on the new router: 404 Not found.
$W deploy vapi && ready vapi          # runs: the router, serving the build's files; runs: the function api/users/[id] ...
r vapi.weft.localhost '/api/hello?name=Ada'      # {"hello":"Ada"}
r vapi.weft.localhost /api/hello.js              # {"hello":"world"}: the function, not its source
r vapi.weft.localhost '/api/users/42?tab=x'      # {"id":"42!","from":null,"path":"/api/users/42?tab=x&id=42"}
r vapi.weft.localhost /u/7                       # {"id":"7!","from":"u","path":"/u/7?from=u&id=7"}
r vapi.weft.localhost /api/cookie -H 'Cookie: name=ada%20l'   # 201 cookie name=ada l
r vapi.weft.localhost '/api/cookie?go=1'         # 307 to /api/hello
r vapi.weft.localhost /api/echo -X POST -H 'content-type: application/json' --data '{"items":2}'  # {"got":{"items":2},...}
r vapi.weft.localhost /api/echo -X POST -H 'content-type: application/json' --data '{"items":'    # 400
r vapi.weft.localhost /api/web -X POST           # 202 posted; DELETE: 405
r vapi.weft.localhost /api/slow                  # 504 The function ran past its 1s time limit.
r vapi.weft.localhost /api/_lib/shout.ts         # 404 Not found. (and /api/users/%5Bid%5D.ts is the function, id=[id])
$W deploy vviteapi && ready vviteapi  # runs: the router, serving the files in `dist`; runs: the function api/time
r vviteapi.weft.localhost /api/time   # {"at":"the function in api/time.ts"}; /package.json and /src/main.js: 404
$W deploy vexpapi && ready vexpapi    # warning: api/: (whole folder): not run: ...; runs: a web process, `node .weft/server-host.mjs src/index.ts`
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written, on Node 26.14.0 (the
TypeScript functions by Node's own type stripping), and Chromium opening `http://vviteapi.weft.localhost:8080/` at
desktop and phone widths read "Built by Vite, asked the function in api/time.ts" from the page's own fetch.

### 113. Functions in api/ beside a server made for Vercel

Decision 0136. acme/vexpapi (flow 112) is Express in TypeScript, `src/index.ts` exporting its app with routes `/`,
`/hi` and `/api/express`, now with `api/users/[id].ts` beside `api/hello.js`, and `public/logo.txt`. acme/vbunapi is
Elysia on Bun (`bunVersion` `1.x`), whose `src/index.ts` only calls `.listen(3000)`, with `api/hello.ts` importing
`api/_lib/greet.ts`, `api/users/[id].ts` exporting `GET`, and `public/logo.txt`.

```sh
$W deploy vexpapi && ready vexpapi
$W deployments list vexpapi   # runs: a web process, `node .weft/server-host.mjs src/index.ts`; runs: the function api/users/[id]; runs: the function api/hello
r vexpapi.weft.localhost /hi              # Express at /hi, pid 8
r vexpapi.weft.localhost /api/users/42    # {"id":"42","from":"a TypeScript function","pid":8}: the same process
r vexpapi.weft.localhost /api/users/42.ts # the same, as Vercel's rewrite of a function's extension reads it
r vexpapi.weft.localhost /api/hello.js    # a function beside a server
r vexpapi.weft.localhost /api/express     # 404 Not found.: on Vercel too, the rest of /api is 404 before the server
r vexpapi.weft.localhost /logo.txt        # a file from public
r vexpapi.weft.localhost /src/index.ts    # 404 from Express: nothing of the checkout is served, nor /package.json or /.weft
$W projects create vbunapi --repo acme/vbunapi && $W deploy vbunapi && ready vbunapi
$W deployments list vbunapi   # runs: a web process, `bun .weft/server-host.mjs src/index.ts`; ... runs on Node 26.14.0 with npm and Bun 1.4.5
r vbunapi.weft.localhost /hi                   # Elysia at /hi, pid 8
r vbunapi.weft.localhost '/api/hello?name=Ada' # Hello, Ada, from Bun 1.4.5
r vbunapi.weft.localhost /api/users/7          # {"id":"7","pid":8,"bun":"1.4.5"}
r vbunapi.weft.localhost /api/_lib/greet.ts    # 404 Not found.
r vbunapi.weft.localhost /hi -H 'x-weft-function: api/hello'   # Elysia at /hi, pid 8: a visitor's header is dropped
r main--vbunapi.preview.weft.localhost /api/hello              # 401
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written. The first deploy of
acme/vbunapi answered every function with Elysia's `NOT_FOUND`: Elysia calls `server.reload` with its own `fetch` once its
modules are in, which replaced the host's. The host now treats what `reload` is given as it treats `Bun.serve`'s options,
and a route of the server's own that a function's path could reach (a `/api/*` or a `/*`); seven shapes (`Bun.serve`
with routes and a reload, with and without a `/api/*` route; routes alone with a `/*`; a plain `Bun.serve`; a `fetch`
export; a `node:http` server; a Node handler) then answered each function on Bun 1.4.4 by hand, and the agent built on it answered as above.

### 114. Functions in api/ beside a framework's own server

Decision 0137. acme/vnextapi is Next.js 15.5.4 (`next build`, started by `npm run start`) with a page at `/`, its own API
route `app/api/own/route.js`, `api/hello.js` importing `api/_lib/greet.js`, and `api/users/[id].js`. acme/vnitro and
acme/vnitrobun (flow 111) gained `api/hello.js` and `api/users/[id].ts` (a web handler exporting `GET`) beside Nitro's own
`/api/who`. acme/vkitapi is SvelteKit with `@sveltejs/adapter-node` (`node build`, which listens with `{port, host}`), its
own `src/routes/api/own/+server.js`, and `api/hello.js`.

```sh
$W projects create vnextapi --repo acme/vnextapi && $W deploy vnextapi && ready vnextapi
$W deployments list vnextapi   # runs: Next.js's server, `npm run start`; runs: the function api/users/[id]; runs: the function api/hello
r vnextapi.weft.localhost /api/own               # {"from":"Next.js","path":"/api/own","pid":21}: Next.js keeps its own API routes
r vnextapi.weft.localhost '/api/hello?name=Ada'  # Hello from a Vercel function beside Next.js, Ada (pid 21): the same process
r vnextapi.weft.localhost /api/hello.js          # the function
r vnextapi.weft.localhost /api/users/42.js       # {"id":"42","pid":21}
r vnextapi.weft.localhost /api/_lib/greet.js     # 404, Next.js's page: never a function, never its source
r vnextapi.weft.localhost /api/own -H 'x-weft-function: api/hello'   # Next.js's own route: a visitor's header is dropped
$W deploy vnitro && ready vnitro && $W deploy vnitrobun && ready vnitrobun
$W deployments list vnitrobun  # runs: Nitro's server, `bun .output/server/index.mjs`; ... runs on Node 26.14.0 with npm and Bun 1.4.5
r vnitro.weft.localhost '/api/hello?name=Ada'    # Hello from a Vercel function beside Nitro on Node, Ada (pid 8)
r vnitrobun.weft.localhost /api/users/7.ts       # {"id":"7","pid":8}, on Bun
r vnitro.weft.localhost /api/who                 # 404 Not found.: Nitro's own /api route, as on Vercel
r vnitro.weft.localhost / -H 'x-weft-function: api/hello'   # Hello from Nitro on Node v26.14.0
$W projects create vkitapi --repo acme/vkitapi && $W deploy vkitapi && ready vkitapi
r vkitapi.weft.localhost '/api/hello?name=Ada'   # Hello from a Vercel function beside SvelteKit, Ada (pid 8)
r vkitapi.weft.localhost /api/own                # 404 Not found.: SvelteKit's own /api route, as on Vercel
r main--vnextapi.preview.weft.localhost /api/hello   # 401
tr '\0' '\n' < /proc/<next-server's pid>/environ | grep -E '^(NODE_OPTIONS|BUN_OPTIONS)='   # --import="<build>/.weft/preload.mjs", --preload=<build>/.weft/preload.mjs
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written, `/` answering each
framework's own page, `/api/hello/` and `/api/users/42` the functions, and `/api/nothing` 404 beside all four. Next.js's
`sh -c next start` and `next-server` both carried the preload in `NODE_OPTIONS`, and the functions answered from the
process that answers Next.js's own route (pid 21 in its container). Astro was not run: it listens as Next.js and Nitro do.

### 115. Builds see Vercel's variables

Decision 0138. acme/venv is a `vercel.json` whose `buildCommand` writes what the build saw into `public/env.txt`.
acme/vkitauto is SvelteKit 2.27.3 whose only adapter is `@sveltejs/adapter-auto` ^6 (no `adapter-vercel` in its
dependencies), with a root page and `src/routes/blog/[slug]`, rendered on request from its slug and query. acme/vnitrovc
is acme/vnitro without `api/`, its `nitro.config.ts` naming `preset: "vercel"`.

```sh
$W deploy venv && ready venv && r venv.weft.localhost /env.txt
    # VERCEL=1 CI=1 VERCEL_ENV=production github acme/venv@main a8642f5844f2d82d726a7a2be5773d25ef6b2003
echo -n 0 | $W env set venv CI && ready venv && r venv.weft.localhost /env.txt   # ... CI=0 ...: the project's own wins
$W env unset venv CI && ready venv && r venv.weft.localhost /env.txt            # ... CI=1 ... again
git push ... HEAD:refs/heads/feature/login && $W deploy venv --branch feature/login && ready venv
cat /tmp/weft-e2e/data-a/builds/*/<its revision>/public/env.txt   # VERCEL=1 CI=1 VERCEL_ENV=preview github acme/venv@feature/login <sha>
$W projects create vkitauto --repo acme/vkitauto && $W deploy vkitauto && ready vkitauto
    # runs: a build output's routes, files and functions; .vercel/output/functions: index.func, index/__data.json.func, ![-]/catchall.func
r vkitauto.weft.localhost /                      # 200, <h1>SvelteKit on adapter-auto, built for Vercel</h1>
r vkitauto.weft.localhost /__data.json           # 200, {"type":"data","nodes":[null,null]}
r vkitauto.weft.localhost '/blog/hello?page=2'   # 200, <h1>Post hello, page 2, rendered in none</h1>
r vkitauto.weft.localhost /blog/hello/__data.json   # 200, its slug and page
r vkitauto.weft.localhost /nothing               # 404, SvelteKit's own page
$W deploy vnitro && $W deploy vnitrobun && $W deploy vnextapi   # each: runs Nitro's (or Next.js's) own server, as in flow 114
jq -r .preset <vnitro's build>/.output/nitro.json   # node-server, and no .vercel/output
$W projects create vnitrovc --repo acme/vnitrovc && $W deploy vnitrovc && ready vnitrovc
    # runs: a build output's routes, files and functions; .vercel/output/functions: __fallback.func
r vnitrovc.weft.localhost /                      # Hello from Nitro, built for Vercel, on Node v26.14.0
r vnitrovc.weft.localhost /nothing               # 404, Nitro's own JSON
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written, and flow 114's answers
from vnitro, vnitrobun and vnextapi (`/`, `/api/hello`, `/api/users/42`) unchanged. The first run on the build before
the fix answered vkitauto's `/` with 404: the root SvelteKit renders on request is `functions/index.func`, routed to
`dest: "/"`, which Weft read as naming no function. "rendered in none" is right for now: the app is not given
`VERCEL_ENV` at run time (decision 0138's consequences).

### 116. Nitro and Nuxt builds are not told they are on Vercel

Decision 0138, its second form. acme/vnuxtimg is Nuxt 3.17.7 with `@nuxt/image` 1.11.0 in its `modules` and no
provider named, a `pages/index.vue` with `<NuxtImg src="/dot.png" width="40">` and a 64×64 `public/dot.png`. acme/vnitro
is flow 114's, its `build` script first writing what the build sees into `public/seen.txt`.

```sh
$W deploy vnuxtimg && ready vnuxtimg              # runs: Nuxt's server, `node .output/server/index.mjs`
r vnuxtimg.weft.localhost / | grep -o '<img[^>]*>'
    # ... srcset="/_ipx/w_40/dot.png 1x, /_ipx/w_80/dot.png 2x" src="/_ipx/w_40/dot.png"
r vnuxtimg.weft.localhost /_ipx/w_40/dot.png      # 200 image/png, 40 x 40
r vnuxtimg.weft.localhost /_ipx/w_80/dot.png      # 200 image/png, 64 x 64 (ipx does not enlarge)
$W deploy vnitro && ready vnitro && r vnitro.weft.localhost /seen.txt
    # VERCEL=unset VERCEL_ENV=unset VERCEL_TARGET_ENV=production CI=1 acme/vnitro@main
jq -r .preset <vnitro's build>/.output/nitro.json # node-server
r vnitro.weft.localhost /api/hello                # Hello from a Vercel function beside Nitro on Node, stranger (pid 8)
echo -n 1 | $W env set vnitro VERCEL && ready vnitro   # runs: a build output's routes, files and functions
r vnitro.weft.localhost /seen.txt                 # VERCEL=1 VERCEL_ENV=unset ...: the project's own wins
$W env unset vnitro VERCEL && ready vnitro        # runs: Nitro's server again, its function answering
$W deploy venv && ready venv && r venv.weft.localhost /env.txt
    # VERCEL=1 CI=1 VERCEL_ENV=production VERCEL_TARGET_ENV=production github acme/venv@main <sha>
$W deploy venv --branch feature/login && cat <its build>/public/env.txt   # ... VERCEL_ENV=preview VERCEL_TARGET_ENV=preview ...
$W deploy vnitrovc && r vnitrovc.weft.localhost / # Hello from Nitro, built for Vercel, on Node v26.14.0
```

Last run 8 December 2026, on the stack restarted on this build: every answer above as written. On the build before the
fix, with flow 115's `NITRO_PRESET=node-server`, vnuxtimg's image asked for `/_vercel/image?url=%2Fdot.png&w=320&q=100`,
which its Node server answered 404: `@nuxt/image` takes Vercel's provider when `std-env` sees `VERCEL` or `VERCEL_ENV`.

### 117. A deploy's URLs and ids at build and run time

Decision 0139, on the stack restarted on this build (`tools/e2e/down.sh`, `tools/e2e/up.sh`). acme/venv is flow 116's
static project, its build now also writing `public/urls.txt` and its vercel.json given an `ignoreCommand` that prints
`previous=${VERCEL_GIT_PREVIOUS_SHA:-unset} head=$(git rev-parse HEAD)` and exits 1. acme/vnextapi is flow 115's Next.js
15.5.4 app, its layout given `metadata.openGraph.images = "/og.png"` and a new page, `app/env/page.js`, rendered on
request (`dynamic = "force-dynamic"`), that shows the variables it runs with. acme/vbox is new: a Dockerfile `FROM
node:22-alpine` and a `server.js` that answers with the same variables.

```sh
$W deploy venv && ready venv && r venv.weft.localhost /urls.txt
    # url=main--venv.preview.weft.localhost branch=main--venv.preview.weft.localhost production=venv.weft.localhost
    # project=prj_hf7hyeqtv0k8bjyv deployment=rev_0vftw87mnj4v7kjm previous=unset
# commit, push to the bare repository, and deliver the push signed with the stack's webhook secret
$W logs venv | grep previous=     # previous=ee3918fa... head=c6a98dc2...: the commit main last went live with
$W domains add venv www.venv-shop.example && $W domains add venv venv.example
$W deploy venv && ready venv && r venv.weft.localhost /urls.txt    # ... production=venv.example ...
$W deploy vnextapi && ready vnextapi
r vnextapi.weft.localhost /    | grep -o '<meta property="og:image"[^>]*>'   # content="https://vnextapi.weft.localhost/og.png"
r vnextapi.weft.localhost /env | grep -o '<pre>[^<]*</pre>'
    # VERCEL=1 CI=unset VERCEL_ENV=production url=main--vnextapi.preview.weft.localhost
    # production=vnextapi.weft.localhost deployment=rev_2x3kdntpnnzr1p9z sha=9b020c7 previous=unset region=unset
$W env set vnextapi VERCEL_PROJECT_PRODUCTION_URL mine.example    # deploys again
r vnextapi.weft.localhost /    # og:image https://mine.example/og.png; /env says production=mine.example
$W run vnextapi 'echo "VERCEL=$VERCEL CI=${CI:-unset} env=$VERCEL_ENV url=$VERCEL_URL production=$VERCEL_PROJECT_PRODUCTION_URL ref=$VERCEL_GIT_COMMIT_REF"'
    # VERCEL=1 CI=unset env=production url=main--vnextapi.preview.weft.localhost production=[redacted] ref=main
$W deploy vnuxtimg && ready vnuxtimg && r vnuxtimg.weft.localhost /_ipx/w_40/dot.png   # 200 image/png
jq '{VERCEL, VERCEL_ENV}' <data>/builds/<vnuxtimg>/<revision>.vercel.json             # "1", "production"
$W projects create vbox --repo acme/vbox && $W env set vbox GREETING hello-box --no-redeploy
$W deploy vbox && ready vbox && r vbox.weft.localhost /
    # VERCEL=unset VERCEL_ENV=unset VERCEL_URL=unset GREETING=hello-box
```

Last run 8 December 2026: every answer above as written. The deploy asked for by hand ran no `ignoreCommand`, as
decision 0068 says; the push did. In `weft run`'s log only `production=` was hidden, the one value the project had set
itself. vbox's first deploy failed with "/tmp/weft-e2e/data-a is closed to the app's user (65534)": the stack's agent
runs as root, and `tools/e2e/up.sh` made its data folder 0700 under its own `umask 077`, which an image's app cannot
pass through; `chmod 0711` on that folder (search, no listing) let the next deploy start, and `up.sh` now makes it so.

### 118. A framework's build sees Vercel's variables under its prefix

Decision 0140, on flow 117's stack with only its agent stopped and started again on this build, as `tools/e2e/up.sh`
starts it. acme/vnextapi is flow 117's Next.js app, still with the project's
own `VERCEL_PROJECT_PRODUCTION_URL=mine.example`, given `app/prefixed/shown.js`, a client component (`"use client"`)
that shows `ran=` (`server`, then `browser` once it runs there) and `NEXT_PUBLIC_VERCEL_URL`, `NEXT_PUBLIC_VERCEL_ENV`,
`NEXT_PUBLIC_VERCEL_PROJECT_PRODUCTION_URL` and `NEXT_PUBLIC_VERCEL_GIT_COMMIT_REF`, and `app/prefixed/page.js`, which
renders it.

```sh
$W env set vnextapi NEXT_PUBLIC_VERCEL_ENV mine --no-redeploy
$W deploy vnextapi --branch main && ready vnextapi
r vnextapi.weft.localhost /prefixed | grep -o '<p>.*</p>'    # with React's <!-- --> markers taken out:
    # <p>ran=server url=main--vnextapi.preview.weft.localhost env=mine production=mine.example ref=main</p>
r vnextapi.weft.localhost /_next/static/chunks/app/prefixed/page-<hash>.js | grep -o '"main--vnextapi[^"]*"'
    # "main--vnextapi.preview.weft.localhost": inlined in the code the browser runs
tr '\0' '\n' < /proc/<next-server>/environ | grep -E '^(NEXT_PUBLIC_[A-Z_]*|VERCEL_URL|TURBO_CI_VENDOR_ENV_KEY)=' | cut -d= -f1
    # NEXT_PUBLIC_VERCEL_ENV VERCEL_URL: the project's own and decision 0139's, no copy
$W deploy vnuxtimg --branch main && ready vnuxtimg && r vnuxtimg.weft.localhost /_ipx/w_40/dot.png   # 200 image/png
```

Last run 8 December 2026: every answer above as written. `env=mine` is the project's own `NEXT_PUBLIC_VERCEL_ENV`,
which the copy did not replace, and `production=mine.example` is the copy of the project's own
`VERCEL_PROJECT_PRODUCTION_URL`, as Vercel copies from what the build sees. The Nuxt build, given the `NUXT_ENV_`
copies by the same code the unit tests hold, still built the Node server Weft runs, its images served by ipx.

### 119. A deploy is told what its commit says and who made it

Decision 0141, on flow 118's stack with only its agent stopped and started again on this build. acme/venv's
`vercel.json` is given an `ignoreCommand` that logs the first line of what the commit says and skips the deploy when it
holds `[skip deploy]`, as Vercel's community answer has it, and a build command that also writes
`public/commit.txt` from `VERCEL_GIT_COMMIT_MESSAGE` and `VERCEL_GIT_COMMIT_AUTHOR_NAME`:

```json
"ignoreCommand": "echo \"asks=$(echo \"$VERCEL_GIT_COMMIT_MESSAGE\" | head -1)\"; echo \"$VERCEL_GIT_COMMIT_MESSAGE\" | grep -qF \"[skip deploy]\""
```

```sh
git -c user.name="Ada Lovelace" commit -m "Fix a typo [skip deploy]" && git push <venv.git> HEAD:main
python3 push.py acme/venv main <sha>            # GitHub's signed push, as flow 117 delivers it
$W deployments list venv                         # the newest: skipped: ... exited 0: vercel.json's ignoreCommand skips this deploy
$W logs venv | grep asks=                        # asks=Fix a typo [skip deploy]
git -c user.name="Zoë Ångström" commit -m "Show the commit's note" -m "It has a body line." && git push ... && python3 push.py ...
ready venv && r venv.weft.localhost /commit.txt
    # message=Show the commit's note
    #
    # It has a body line.
    # by=Zoë Ångström
```

acme/vnextapi's `app/env/page.js` (rendered on request) adds `author=` and the first line of the message, and
`app/prefixed/shown.js`, flow 118's client component, adds `NEXT_PUBLIC_VERCEL_GIT_COMMIT_AUTHOR_NAME`:

```sh
git -c user.name="Ada Lovelace" commit -m "Show who made the commit" -m "Body: on the env page." && git push ...
$W deploy vnextapi && ready vnextapi
r vnextapi.weft.localhost /env | grep -o '<pre>[^<]*</pre>'
    # ... GREETING=unset author=Ada Lovelace message=Show who made the commit
r vnextapi.weft.localhost /prefixed | grep -o '<p>.*</p>'    # with React's <!-- --> markers taken out:
    # <p>ran=server url=main--vnextapi.preview.weft.localhost env=mine production=mine.example ref=main author=Ada Lovelace</p>
r vnextapi.weft.localhost /_next/static/chunks/app/prefixed/page-<hash>.js | grep -o '"Ada Lovelace"'   # inlined
$W run vnextapi 'echo "by=$VERCEL_GIT_COMMIT_AUTHOR_NAME says=$(echo "$VERCEL_GIT_COMMIT_MESSAGE" | tail -1)"'
    # by=Ada Lovelace says=Body: on the env page.
```

Last run 8 December 2026: every answer above as written. The skipped push's `ignoreCommand` was the only step that ran
for it; the next push's own `ignoreCommand` logged `asks=Show the commit's note` and let it build. The message kept its
blank line and body, and the author's accents came through whole, at build time, in the running app and in `weft run`.

### 120. A deploy is told GitHub's ids for its repository, its author and its pull request

Decision 0142, on flow 119's stack with the control plane and agent stopped and started again on this build (`down.sh`,
`up.sh`; migration 0061 adds the column). acme/ghids is a Node server with this `vercel.json`, its `server.js`
answering `run repo=… login=… pr=… has_pr=…` from the same three variables:

```json
{ "buildCommand": "mkdir -p public && echo \"repo=$VERCEL_GIT_REPO_ID login=$VERCEL_GIT_COMMIT_AUTHOR_LOGIN pr=$VERCEL_GIT_PULL_REQUEST_ID.\" > public/build.txt",
  "ignoreCommand": "[ \"$VERCEL_GIT_COMMIT_REF\" != main ] && [ -z \"$VERCEL_GIT_PULL_REQUEST_ID\" ]" }
```

`push_ids.py` is flow 117's `push.py` with GitHub's `repository.id` and `head_commit.author.username` in its payload.

```sh
$W projects create ghids --repo acme/ghids
python3 push_ids.py acme/ghids main <sha> 117716146 Ada-L
ready ghids && r ghids.weft.localhost /         # run repo=117716146 login=Ada-L pr= has_pr=true
cat $BUILDS/<prj>/<rev>/public/build.txt          # repo=117716146 login=Ada-L pr=.
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/ghids&branch=feature/a&number=12'
python3 push_ids.py acme/ghids feature/a <sha> 117716146 'dependabot[bot]'     # and feature/b, with no pull request
$W deployments list ghids                       # both skipped: the team had no installation of the App to ask
$W members add octocat && python3 install.py octocat acme ghids                 # flow 23's install, as octocat
$W github repos                                 # acme/ghids  private
# a new commit on each branch, pushed and delivered again:
$W deployments list ghids                       # feature/a running; feature/b skipped by its ignoreCommand
cat .../<feature/a's rev>/public/build.txt        # repo=117716146 login=dependabot[bot] pr=12.
$W run ghids --deployment <feature/a's rev> 'echo "repo=$VERCEL_GIT_REPO_ID login=$VERCEL_GIT_COMMIT_AUTHOR_LOGIN pr=$VERCEL_GIT_PULL_REQUEST_ID"'
    # repo=117716146 login=dependabot[bot] pr=12
$W env set ghids GREETING hello                 # deploys main and feature/a again
    # main's build: repo=117716146 login=Ada-L pr=.   feature/a's: repo=117716146 login=dependabot[bot] pr=12.
$W deploy ghids && ready ghids && r ghids.weft.localhost /      # run repo=117716146 login=undefined pr= has_pr=true
python3 push_ids.py acme/ghids main <v2 sha> 117716146 'ada; touch /tmp/pwned-ghids'
ready ghids && r ghids.weft.localhost /         # login=undefined; /tmp/pwned-ghids does not exist
psql ... -c "select id, branch, github from revisions where project = '<prj>' order by created_at"
```

Last run 8 December 2026: every answer above as written. The first pushes of `feature/a` and `feature/b` were both
skipped because the e2e control plane comments only through the GitHub App, and no installation of it covered
acme/ghids: nobody could be asked, so no pull request was known, as the decision says. Once octocat installed it, the
push of `feature/a` was told pull request 12 and built, and `feature/b` was skipped. The stored column read
`{"repo":117716146,"author":"Ada-L"}` for main's push and the variable change's redeploy of it,
`{"repo":117716146,"author":"dependabot[bot]","pull_request":12}` for `feature/a`'s and its redeploy, and
`{"repo":117716146}` for the deploy by hand and for the push whose login was not in GitHub's shape.

### 121. A Hydrogen 2 storefront runs its Oxygen worker as on Vercel

A repository in Hydrogen 2's shape (`@shopify/remix-oxygen` among its dependencies, from a folder in the repository, as
the e2e stack has no registry): its build writes `dist/client/build/entry.js` and an Oxygen worker,
`dist/worker/index.js`, whose `fetch(request, env, context)` opens a cache with `caches.open`, calls
`context.waitUntil` and answers with `env.PUBLIC_STORE_DOMAIN`, `env.VERCEL_ENV` and whether it got a cache.

```sh
$W projects create hydro --repo acme/hydro && $W deploy hydro
ready hydro      # runs: Hydrogen's server, `node .weft/server-host.mjs dist/worker/index.js --oxygen`
r hydro.weft.localhost /products          # Storefront of mock.shop at /products in production, with no cache
r hydro.weft.localhost /build/entry.js    # client code
$W logs hydro | grep Warning              # Warning: "SESSION_SECRET" env var not set - using default value "foobar"
                                          # Warning: "PUBLIC_STORE_DOMAIN" env var not set - using default value "mock.shop"
$W env set hydro PUBLIC_STORE_DOMAIN shop.example.com      # deploys it again
r hydro.weft.localhost /                  # Storefront of shop.example.com at / in production, with no cache
$W logs hydro | grep Warning              # the new revision warns of SESSION_SECRET alone
```

Last run 8 December 2026: every answer above as written, the worker under the agent's runc, on the Node the agent
chose. Before the host gave `env` Vercel's defaults, the first run answered "Storefront of undefined", where Vercel's
builder gives `mock.shop`, and Hydrogen's template throws with no `SESSION_SECRET`.

### 122. A deploy file's `env` is the running app's, and its `build.env` the build's

A Node server (`npm run start`) whose `vercel.json` is
`{ "env": { "GREETING": "hello from vercel.json", "STAGE": "from-config" }, "build": { "env": { "BUILD_ONLY": "seen-at-build" } } }`,
its build writing `public/build.txt` with what it saw of `GREETING` and `BUILD_ONLY`, and its server answering with
`GREETING`, `STAGE`, `BUILD_ONLY` and `VERCEL_ENV`.

```sh
$W projects create envsplit --repo acme/envsplit && $W deploy envsplit && ready envsplit
r envsplit.weft.localhost /hi     # GREETING=hello from vercel.json STAGE=from-config BUILD_ONLY=(unset) VERCEL_ENV=production
cat /tmp/weft-e2e/data-a/builds/<project>/<revision>/public/build.txt   # build saw GREETING=(unset) BUILD_ONLY=seen-at-build
$W env set envsplit GREETING hello-from-the-project   # deploys it again
r envsplit.weft.localhost /hi     # GREETING=hello-from-the-project STAGE=from-config BUILD_ONLY=(unset) VERCEL_ENV=production
$W run envsplit 'echo "GREETING=$GREETING STAGE=$STAGE BUILD_ONLY=${BUILD_ONLY:-(unset)}"'
                                  # GREETING=[redacted] STAGE=from-config BUILD_ONLY=(unset): the project's value, redacted
# in a checkout of it whose vercel.json adds "devCommand": "node server.js", with origin git@github.com:acme/envsplit.git:
$W link && $W dev                 # envsplit runs at http://envsplit.localhost, with its 1 preview variables: node server.js
curl -H 'Host: envsplit.localhost' http://127.0.0.1/dev
                                  # GREETING=hello-from-the-project STAGE=from-config BUILD_ONLY=(unset) VERCEL_ENV=(unset)
```

Last run 8 December 2026: every answer above as written, the app and the one-off command under the agent's runc.

### 123. A server made for Vercel has the `public` its build writes served before it

acme/vpubbuilt depends on Express 5 (fetched from the registry) and has an `index.js` exporting an app that answers
`/hi`, and a `build` script, `node build.js`, which writes `public/logo.txt`; the checkout has no `public` folder.

```sh
$W projects create vpubbuilt --repo acme/vpubbuilt && $W deploy vpubbuilt && ready vpubbuilt
                                   # runs: a web process, `node .weft/server-host.mjs index.js`
r vpubbuilt.weft.localhost /logo.txt   # 200 text/plain: a file the build wrote
r vpubbuilt.weft.localhost /hi         # Hello from Express at /hi
$W deploy vhono && ready vhono         # src/index.ts exports a Hono app; no public folder at all
r vhono.weft.localhost /               # 200: Hello from Hono
r vhono.weft.localhost /api/world      # {"hello":"world"}
r vexpress.weft.localhost /logo.txt    # a file from public: committed, as before
```

Last run 8 December 2026: every answer above as written, each app under the agent's runc.

### 124. A static site is found, built and served by Vercel's preset for it

acme/veleventy has an `index.md` and `@11ty/eleventy` 3.1.2 (fetched from the registry), and no build script.
acme/vangular names `@angular/cli` and has a `vercel.json` whose `installCommand` is `true`; its `build` script stands in
for `ng build`, writing `dist/vangular/browser/index.html` and `dist/vangular/server/server.mjs`. acme/vstorybook's
`build` script fails, and its `storybook` is a package in the repository whose program writes
`storybook-static/index.html` with the words it was given.

```sh
$W projects create veleventy --repo acme/veleventy && $W deploy veleventy && ready veleventy
                                       # runs: the router, serving the files in `_site`
r veleventy.weft.localhost /           # <h1>Hello from Eleventy</h1>: `npx @11ty/eleventy` ran, as Vercel's preset says
$W deploy vangular && ready vangular   # runs: the router, serving the files in `dist/vangular/browser`
r vangular.weft.localhost /            # <h1>Angular browser build</h1>
r vangular.weft.localhost /server/server.mjs   # 404: only the browser folder is served
$W deploy vstorybook && ready vstorybook       # runs: the router, serving the files in `storybook-static`
r vstorybook.weft.localhost /          # <h1>Storybook: build</h1>: `storybook build` ran, not the build script
```

Last run 8 December 2026: every answer above as written, each build under the agent's runc.

### 125. A single-page app answers every path with its page, as Vercel's preset routes it

acme/vcra is a Create React App, with no deploy file: `react-scripts` 5.0.1, React 18 (fetched from the registry),
`engines.node` 20.x, a `public/index.html` titled "CRA on Weft" and a `src/index.js` that renders a heading.

```sh
$W projects create vcra --repo acme/vcra && $W deploy vcra && ready vcra
                                         # runs: the router, serving the files in `build`
r vcra.weft.localhost /settings/profile -D -   # 200, the page (<title>CRA on Weft</title>), cache-control: s-maxage=0
r vcra.weft.localhost /static/js/main.<hash>.js -D -   # 200, cache-control: s-maxage=31536000, immutable
r vcra.weft.localhost /static/js/gone.js -D -   # 404: a missing script is not answered with the page
r vcra.weft.localhost / -D -                    # 200, the file itself: public, max-age=0, must-revalidate
```

Last run 8 December 2026: every answer above as written; the build ran `npm install` and `npm run build` on Node
20.20.2, fetched from nodejs.org, under the agent's runc, and the router was this commit's.

### 126. A Gatsby 5 site is built as Vercel builds it, with its pages rendered on request and its Functions

acme/vgatsby is a Gatsby 5 site, with no deploy file: `gatsby` ^5.13.7 and React 18 (fetched from the registry),
`engines.node` 20.x, `trailingSlash: 'always'`. It has:

- a home page and a `/new/` page, and its own 404 page;
- `/ssr/`, which `getServerData` renders on request with an `x-rendered-by` header;
- `/dsg/`, deferred (DSG);
- a Gatsby Function, `src/api/hello.js`;
- in gatsby-node: a permanent redirect `/old/` → `/new/`, a temporary one `/later/` → `/new/`, a 200 from `/docs/*`,
  and an `onPostBuild` of its own that writes `public/own.txt`.

```sh
$W projects create vgatsby --repo acme/vgatsby && $W deploy vgatsby && ready vgatsby
  # warning: `/docs/*` (a `*` with no parameter before it) is not a source Vercel's routing reads, so, as on
  #   Vercel, none of its redirects with status 200 (rewrites) are applied; the others are
  # runs: the functions api/hello, ssr/index.html, dsg/index.html and their page data
r vgatsby.weft.localhost /about -D -          # 308 to /about/ (Gatsby's trailing slash)
r vgatsby.weft.localhost /old/ -D -           # 308 to /new/;  /later/ 307 to /new/
r vgatsby.weft.localhost /new/                # 200, <h1>The new page</h1>
r vgatsby.weft.localhost /own.txt             # 200, the site's own onPostBuild (it ran before Weft's hook)
r vgatsby.weft.localhost '/ssr/?name=weft' -D -   # 200, x-rendered-by: getServerData, <h1>Rendered for weft</h1>
r vgatsby.weft.localhost /page-data/ssr/page-data.json -D -   # 200, its page data, a strong ETag
r vgatsby.weft.localhost /dsg/ -i            # 200, <h1>Deferred page</h1>, rendered by Gatsby's engine:
                                              #   x-vercel-cache: MISS, then HIT (decision 0148), its page
                                              #   data the same; /ssr/ is rendered every time, with none
r vgatsby.weft.localhost '/api/hello/?name=weft'   # 200, {"hello":"weft","method":"GET"}
r vgatsby.weft.localhost /missing/ -D -       # 404, Gatsby's own 404 page;  /docs/x/ the same
```

Last run 8 December 2026: every answer above as written. The build ran `npm install` and `npm run build` (Gatsby
5.16.1, as `^5.13.7` resolved) on Node 20.20.2, fetched from nodejs.org, under the agent's runc, with the hook put
in place first. A second deploy, on the build cache's `node_modules`, answered the same. The router was this commit's.
Again on 8 December 2026 with the router that keeps prerendered answers: no warning but `/docs/*`'s, `/dsg/` and
`/page-data/dsg/page-data.json` each MISS then HIT, `/ssr/` with no `x-vercel-cache`.

### 127. A page an ISR function renders is kept, each page of its route apart, and goes to the bucket and back

acme/visr writes what SvelteKit's Vercel adapter (7.0.5) writes for a route with `isr`: `functions/blog/[slug].func`
a link to `render.func`, whose function counts its renders and says which page `__pathname` names, its
`.prerender-config.json` (`expiration` 20, `allowQuery: ["__pathname"]`, `passQuery`, a test `bypassToken`), and the
route `^(/blog/[^/]+?)$` → `/blog/[slug]?__pathname=$1` after the filesystem. With moto on :5056 and the stack
started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`:

```sh
$W projects create visr --repo acme/visr && $W deploy visr && ready visr   # no warning
r visr.weft.localhost /blog/hello -i          # MISS, "Render 1 of /blog/hello"
r visr.weft.localhost /blog/hello -i          # HIT, the same render, Age 0
r visr.weft.localhost /blog/other -i          # MISS, "Render 2 of /blog/other": kept apart by the route's query
r visr.weft.localhost '/blog/hello?utm=mail' -i   # HIT, render 1: utm is not an allowed parameter
# 22 s later, past its expiration:
r visr.weft.localhost /blog/hello -i          # STALE, render 1, Age 28; then HIT, render 3, rendered behind it
r visr.weft.localhost /blog/hello -i -H 'cookie: __prerender_bypass=<the token>'   # BYPASS, render 4
r visr.weft.localhost /blog/hello -i -H 'cookie: __prerender_bypass=<another>'     # HIT, render 3
r visr.weft.localhost /blog/hello -i -H 'x-prerender-revalidate: <the token>'      # REVALIDATED, render 5
r visr.weft.localhost /blog/hello -i          # HIT, render 5
r visr.weft.localhost '/blog/hello?__pathname=/blog/other' -i   # HIT, render 2: a visitor's __pathname wins until
                                              #   route transforms apply (decision 0148)
echo x | $W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket e2e-weft --access-key-id x
# a minute later: weft/isr/<project>/<revision>/router/<sha256 of each key> and its manifest.json in the bucket
```

Last run 8 December 2026: every answer above as written, each kept page one line of JSON (its key, status, headers
and when it was rendered) and its body. The stack restarted with the router and agent
of this commit served `/blog/hello` from the kept file (STALE, Age 58) and rendered it again behind. A second deploy,
with the bucket connected, kept two pages and sent them and its build to the bucket; with the agent stopped and that
revision's build and kept pages removed from the server, the agent started again took both from the bucket:
`/blog/hello` and `/blog/two` answered their first renders (STALE, Age 67), and a new page rendered.

### 128. A build output's route transforms change the request and the answer

acme/visr's build (flow 127) writes, as SvelteKit's Vercel adapter does, a first route `.*` that continues with four
transforms: `request.query` delete `__pathname`, `request.headers` set `x-kit-route: isr`, `response.headers` set
`x-served-by: kit`, and `response.headers` delete every key that starts `x-powered`. A route `^/docs/(.*)$` continues with
`request.path` set to `/inner/$1`. The render function sets `x-powered-by` and says which route header it was given; a
function at `/docs/[...]` says the path it was given.

```sh
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git main   # 5f2ae62
ready visr
python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["warnings"])' \
  /tmp/weft-e2e/data-a/builds/<project>/<revision>.deploy.json            # []
r visr.weft.localhost /blog/hello -i                       # MISS, "Render 1 of /blog/hello (route isr)", x-served-by: kit, no x-powered-by
r visr.weft.localhost /blog/hello -i                       # HIT
r visr.weft.localhost '/blog/other?__pathname=/blog/hello' -i     # MISS, "Render 2 of /blog/other"
r visr.weft.localhost '/blog/hello?%5F%5Fpathname=/blog/other' -i # HIT, "Render 1 of /blog/hello"
r visr.weft.localhost /blog/other -i                       # HIT, "Render 2 of /blog/other"
r visr.weft.localhost /blog/fresh -H 'x-kit-route: from-the-visitor'   # "(route isr)": the visitor's header replaced
r visr.weft.localhost /docs/start                          # "Rendered by the function at /inner/start"
r visr.weft.localhost '/docs/start?x=1'                    # "/inner/start?x=1"
r visr.weft.localhost / -i                                 # index.html, x-served-by: kit
```

Last run 8 December 2026: every answer as written beside it. Without the transforms, the router's test of the same
shape (`a_visitors_own_pathname_never_picks_the_page_kept_or_rendered`) answered the forged `?__pathname=` with another
page's kept render (a HIT): a visitor could pick which page of the route was kept and answered.

### 129. A build output route's conditions say which requests it matches

acme/visr's build (flows 127 and 128) adds, after the filesystem, routes with `has` and `missing`: one guarded by the
router's own `x-weft-function` header (to `/fn?forged=1`), one for a request with an `rsc` header (to `/fn?flight=1`), one
whose host must match `(?<app>[a-z]+)\.weft\.localhost` (to `/fn?site=$app`), `^/members$` answered 403 unless a `session`
cookie matches `[a-z0-9]+`, `^/beta$` for a query parameter `flag` equal to `on` (to `/fn?beta=1`), and `^/odd$` whose
condition's pattern, `(unclosed`, no regular expression engine reads. The function says the path and query it was given.

```sh
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git main   # 7e96f93
ready visr     # one warning: routes: left out, as the router cannot read the pattern `(unclosed` of a condition of `^/odd$` (Opening parenthesis without closing parenthesis)
r visr.weft.localhost /blog-x                               # "Rendered by the function at /blog-x"
r visr.weft.localhost /blog-x -H 'rsc: 1'                   # "/blog-x?flight=1"
r visr.weft.localhost /whose                                # "/whose?site=visr": the host's group fills the destination
r visr.weft.localhost /members                              # 403
r visr.weft.localhost /members -H 'Cookie: session=Not-One' # 403: the value must match whole
r visr.weft.localhost /members -H 'Cookie: theme=dark;session=abc123'   # "/members"
r visr.weft.localhost '/beta?flag=on'                       # "/beta?beta=1&flag=on"
r visr.weft.localhost '/beta?%66lag=on'                     # "/beta?beta=1&%66lag=on": the name read decoded
r visr.weft.localhost '/beta?flag=off'                      # "/beta?flag=off"
r visr.weft.localhost /odd -H 'x-odd: (unclosed'            # "/odd": the route left out
r visr.weft.localhost /anything -H 'x-weft-function: fn'    # "/anything": never the forged route
r visr.weft.localhost /blog/hello                           # "Render 1 of /blog/hello (route isr)": flow 128's routes as they were
```

Last run 8 December 2026: every answer as written beside it, and the router's log named the route it left out. Four of
the domain's tests of the same shape fail with its condition loops taken out
(`a_route_matches_only_a_request_that_holds_what_it_must_have_and_lacks_what_it_must_not` among them).

### 130. vercel.json's conditions are judged as a build output's

acme/vcond is a static site (`public/`) whose vercel.json rewrites `/dashboard` to `/admin.html` for a `role` cookie
`{"eq": "admin"}` and to `/guest.html` otherwise, `/beta` to `/beta-on.html` unless an `x-opt-out` header matches
`(?:a|a)*(?!q)b`, and `/search` to `/found.html` for a query parameter `q s` with `{"pre": "we"}`. Before decision 0151 the
`eq` was dropped, so a `guest` cookie reached the admin page, and a header that made the `missing` pattern give up let
`/beta` through.

```sh
$W projects create vcond --repo acme/vcond && $W deploy vcond && ready vcond
r vcond.weft.localhost /dashboard -b role=admin             # "admin area"
r vcond.weft.localhost /dashboard -b role=guest             # "guest": the test is applied, not dropped
r vcond.weft.localhost /dashboard                           # "guest"
r vcond.weft.localhost /beta -H "x-opt-out: $(python3 -c 'print("a"*25+"c")')"   # 404: a value the pattern gives up on keeps the route away
r vcond.weft.localhost /beta -H 'x-opt-out: aab'            # 404
r vcond.weft.localhost /beta -H 'x-opt-out: zzz'            # "beta on"
r vcond.weft.localhost '/search?q%20s=weft'                 # "found": the name read decoded
r vcond.weft.localhost '/search?q+s=other'                  # 404
# a commit whose test is {"is": "admin"}:
$W deploy vcond && $W deployments list vcond   # failed: "vercel.json: `rewrites[0].has[0]` cannot be read: its value has a test Vercel does not name, `is`"; production still rev_2j34bv00vny80jvd
```

Last run 8 December 2026: every answer as written beside it. The route table's tests of the same cases
(`a_value_written_as_tests_applies_the_route_only_to_a_value_that_passes_them`,
`a_value_its_pattern_cannot_judge_in_time_never_lets_the_route_apply`, `reads_a_query_parameter_by_its_decoded_name_and_value`)
fail with the old reading put back: tests ignored, a pattern that gives up counted as a miss, names compared as sent.

### 131. What a route's conditions capture fills it

acme/vcond's vercel.json (flow 130) adds a rewrite of `/team/:name` to `/teams/:team/:name.html` and a header rule
`x-team: :team for :name` on the same source, both for a `team` cookie given no value; a redirect of `/docs` to
`/docs/v:major?from=:host` for an `x-version` header matching `v(?<major>[0-9]+)` and a host matching
`[a-z]+\.weft\.localhost`; and a redirect of `/login` to `/signin?next=:next` for a `next` query parameter given no value.
acme/visr's build output (flow 129) adds `^/bound$`, for a `team` cookie, a host matching `[a-z]+\.weft\.localhost` and a
`next` query parameter, to `/fn?team=$team&host=$host&bound=$next`.

```sh
git -C /tmp/weft-e2e/work/vcond push -q /tmp/weft-e2e/git/acme/vcond.git HEAD:main   # e3249b2
$W deploy vcond && ready vcond
r vcond.weft.localhost /team/alice -b team=acme -i          # 200, "x-team: acme for alice", "acme alice"
r vcond.weft.localhost /team/alice                          # 404: no cookie, no rewrite
r vcond.weft.localhost /docs -H 'x-version: v3' -o /dev/null -w '%{http_code} %{redirect_url}\n'   # 307 .../docs/v3?from=vcond.weft.localhost
r vcond.weft.localhost /docs -H 'x-version: beta'           # 404
r vcond.weft.localhost '/login?next=%0D%0ASet-Cookie:%20x=1' -D - -o /dev/null   # 307, "location: /signin?next=%0D%0ASet-Cookie%3A%20x%3D1", no Set-Cookie
r vcond.weft.localhost '/login?next=/a%26b' -o /dev/null -w '%{redirect_url}\n'  # .../signin?next=%2Fa%26b
r vcond.weft.localhost /team/alice -b 'team=:name$1' -i     # 404, "x-team: :name$1 for alice": never filled again
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git HEAD:main     # 670ce61
$W deploy visr && ready visr
r visr.weft.localhost '/bound?next=/a%26b%0D%0A' -H 'Cookie: team=acme'   # "/bound?team=acme&host=visr.weft.localhost&bound=%2Fa%26b%0D%0A&next=/a%26b%0D%0A"
r visr.weft.localhost '/bound?next=x'                       # "/bound?next=x": no cookie, no route
r visr.weft.localhost '/bound?next=x' -H 'Cookie: team=$host'   # "...team=$host&host=visr.weft.localhost&bound=x...": never filled again
```

Last run 8 December 2026: every answer as written beside it, and flow 130's answers unchanged. The nine tests of these
cases in the domain (`a_key_given_no_value_binds_the_value_it_holds_under_its_name`,
`a_key_given_no_value_fills_the_destination_by_its_name_over_a_segment_of_the_same_name`,
`a_header_rule_fills_its_names_and_values_only_once_something_is_captured` and the rest) failed before the change.

### 132. A rewrite's query

acme/vapi (flow 112's functions) gains `api/q.js`, which answers its URL and query, and rewrites of `/blog/:slug` to
`/api/q` and `/find` to `/api/q?mode=fast&from=find` beside its `/u/:id` to `/api/users/:id?from=u`. acme/vplain (flow 109's plain
Node server, which answers the URL it was asked for) gains a vercel.json with rewrites of `/v1/:path*` to
`/api/:path*?from=v1`, `/p/:id` to `/item` and `/t/:id` to `/item?tab=info#top`.

```sh
git -C /tmp/weft-e2e/work/vapi push -q /tmp/weft-e2e/git/acme/vapi.git HEAD:main       # f5fa8b3
git -C /tmp/weft-e2e/work/vplain push -q /tmp/weft-e2e/git/acme/vplain.git HEAD:main   # 6bf31d6
$W projects create vapi --repo acme/vapi && $W deploy vapi && ready vapi
$W projects create vplain --repo acme/vplain && $W deploy vplain && ready vplain
r vapi.weft.localhost /blog/hello          # {"url":"/blog/hello?slug=hello","query":{"slug":"hello"}}
r vapi.weft.localhost '/blog/hello?slug=x' # ...{"slug":"x"}: the visitor's value
r vapi.weft.localhost '/blog/a%23b'        # {"url":"/blog/a%23b?slug=a%23b","query":{"slug":"a#b"}}
r vapi.weft.localhost '/find?mode=slow'    # ...{"mode":"slow","from":"find"}
r vapi.weft.localhost '/u/7?from=me'       # {"id":"7!","from":"me",...}
r vplain.weft.localhost '/v1/users?from=me&page=2'   # Hello from a plain server at /api/users?from=me&page=2
r vplain.weft.localhost '/p/7'             # ... at /item?id=7
r vplain.weft.localhost '/p/7?id=9'        # ... at /item?id=9
r vplain.weft.localhost '/t/7'             # ... at /item?tab=info&id=7
r vplain.weft.localhost '/t/7?tab=x'       # ... at /item?id=7&tab=x
```

Last run 9 December 2026: every answer as written beside it. The first run found `/t/7?tab=x` reaching the app as
`/item?id=7`: the destination's fragment stayed in, the visitor's query was joined after it, and the request target cut
everything from the `#`. The destination is now asked for without its fragment; the tests of it
(`a_rewrite_whose_fragment_says_a_parameter_adds_none_and_asks_for_no_fragment`, and the router's
`follows_the_deploys_routes_before_the_app`) failed before that change, as did the tests of the rest.

### 133. A route's `env`

acme/vplain (flow 132) gains a rewrite of `/sec/:p` to `/$SECTION/:p?not=$OTHER` that lists `SECTION` in its `env`, and a
redirect of `/go/:p` to `$SITE_URL/:p` that lists `SITE_URL`. acme/visr (flow 131's build output) gains a route for
`^/named$` that lists `SITE_NAME`, sends the request to `/fn?name=$SITE_NAME&other=$OTHER`, sets `x-site: $SITE_NAME`
and `x-other: $OTHER`, and has a `response.headers` transform setting `x-tagged` to `$SITE_NAME-$OTHER` that lists
`SITE_NAME` too. Each project is given the variables, `OTHER` among them, before its deploy.

```sh
git -C /tmp/weft-e2e/work/vplain push -q /tmp/weft-e2e/git/acme/vplain.git HEAD:main   # 83d1da8
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git HEAD:main       # e27f199
$W env set vplain SECTION docs && $W env set vplain SITE_URL https://example.org && $W env set vplain OTHER never-filled
$W deploy vplain && ready vplain
$W projects create visr --repo acme/visr
$W env set visr SITE_NAME acme && $W env set visr OTHER never-filled
$W deploy visr && ready visr
r vplain.weft.localhost /sec/x             # Hello from a plain server at /docs/x?not=$OTHER
r vplain.weft.localhost /go/start -I       # 307, location: https://example.org/start
r vplain.weft.localhost /v1/a              # ... at /api/a?from=v1: flow 132's rules as they were
r visr.weft.localhost /named -i            # x-site: acme, x-other: $OTHER, x-tagged: acme-$OTHER,
                                           # Rendered by the function at /named?name=acme&other=$OTHER
stat -c %a /tmp/weft-e2e/data-a/builds/prj_*/rev_*.route-env.json   # 600 for each revision
```

Last run 9 December 2026: every answer as written beside it. vplain's file held `SECTION` and `SITE_URL`, visr's
`SITE_NAME`, and the revision deployed before vplain's rules an empty map; none of the agent's, router's or control
plane's logs held a filled value.

### 134. A framework's cache folders, and Vercel's 5 GB

acme/vgatsby (flow 126) is deployed twice from the same commit, with the project's cache emptied first, then once from
a commit that adds `public/robots.txt` (`git add -f`: Gatsby's `.gitignore` leaves `public` out).

```sh
$W deploy vgatsby                          # wait for it: deployments list says running
grep -E "started from|put .* back" /tmp/weft-e2e/data-a/builds/prj_*/<rev>.build.log
du -sh /tmp/weft-e2e/data-a/cache/<prj>/production/{home,kept}
$W deploy vgatsby                          # the same commit again
grep -E "started from|put .* back|added [0-9]+ packages|run queries" <its build log>
mkdir -p public && echo "User-agent: *" > public/robots.txt && git add -f public/robots.txt && git commit -m ...
git push -q /tmp/weft-e2e/git/acme/vgatsby.git HEAD:main   # a14f874
$W deploy vgatsby && grep "commit holds" <its build log>
r vgatsby.weft.localhost /robots.txt       # 200, User-agent: *
```

Last run 9 December 2026: the first build said "started from nothing: no build of this project has kept anything
yet" and kept 991 MB of home (npm's downloads and its metadata, the site having no lockfile) and 201 MB of `.cache` and
`public`; the agent at 1 GB had dropped all of it after the same build. The second said "started from what production's
last build kept on this server", "put .cache back as the last build kept it" and "put public back as the last build kept
it"; npm added its 1,343 packages in 1 minute (4 the first time), Gatsby ran no query again (`run queries in workers`
0/0 against 4/4) and the whole build took 2 min 12 s against 4 min 45 s. Gatsby's webpack steps took as long as before:
the packs in `.cache/webpack` hold the build's absolute folder, which was the revision's own on Weft, so each build
wrote them afresh (until flow 135). The third build said "the commit holds public, so its framework's caches are neither put back nor
kept", ran its 4 queries, left the kept folders as the second build had kept them, and served the committed
`robots.txt`.

### 135. One build path

Every build runs at `/weft/build` in its container (decision 0156), as on Vercel at `/vercel/path0`. The agent is
restarted on the release that does it while acme/vgatsby's production (flow 134) runs a revision built before it, and
acme/nxcache (flow 102) is a project again.

```sh
runc --root /tmp/weft-e2e/data-a/containers/state kill prj_<vgatsby>.<rev>.web KILL   # the agent starts it again
grep -o '"destination": *"[^"]*"' .../bundles/prj_<vgatsby>.<rev>.web/config.json      # its server path and /weft/build
r vgatsby.weft.localhost '/ssr/?name=weft' -D -  # and /dsg/, /new/, '/api/hello/?name=weft': 200 each
git rm --cached public/robots.txt && git commit ... && git push ...   # caches are kept again (flow 134's third build)
$W deploy vgatsby                                 # twice, from the same commit
grep -E "Building (production JavaScript|HTML renderer|Rendering Engines)|Done building" <each build log>
grep -a -o /weft/build <kept>/.cache/webpack/query-engine/0.pack | wc -l
$W projects create nxcache --repo acme/nxcache && $W deploy nxcache   # twice
grep Compiled <each build log>
$W run nxcache 'pwd; find /tmp/weft-e2e -maxdepth 4'
```

Last run 9 December 2026: the old revision came back up with both mounts and `/weft/build` as its working directory,
and served each page (200, `x-rendered-by: getServerData`, "Deferred page", "The new page", `{"hello":"weft"}`). The
first vgatsby build at the one path put back packs that named the old revision's folder; its JavaScript bundles took
7.7 s, its HTML renderer 10.6 s, its rendering engines 22.8 s and Gatsby's build 50 s (every build before: 7.8 to 8.5,
13.4 to 14.8, 26.3 to 29.8 and 57 to 64 s), and the packs it kept named `/weft/build`. The second took 1.2 s, 0.9 s,
4.0 s and 12.7 s, and served the same pages; its 13 packs named `/weft/build` 136,708 times and a revision's own
folder 90 times, all in two packs and all older entries for three revisions built before the change, which webpack had
not dropped. nxcache's first build compiled in 3.8 s, from nothing, and kept packs naming `/weft/build` alone; its
second put `.next/cache` back and compiled in 1.1 s, and served `/` (200). `weft run` printed `/weft/build`, found
`.next`, `node_modules` and Next.js 15.5.7, and its container held nothing under `/tmp/weft-e2e` but the toolchain it
was given.

### 136. Hugo and Zola

A Hugo or Zola site needs no `package.json` (decision 0157): the server fetches the program from GitHub's releases,
checks it, and keeps it as it keeps Node. This sandbox cannot reach GitHub's release downloads, and installing what
Ubuntu's own Hugo needs to run was refused, so the releases are a stand-in GitHub in a folder (as in
`specs/features/site-programs.feature`): each archive holds a `hugo` or `zola` that writes the site's index into
`public/`, saying which release ran. The real programs are built with by the conformance suite's Hugo and Zola entries
on a GitHub runner.

```sh
# /tmp/weft-e2e/gh/github/gohugoio/hugo/releases/download/v0.139.0/: hugo_extended_0.139.0_linux-amd64.tar.gz and
#   hugo_0.139.0_checksums.txt (its sum, and a line for another archive); v0.140.0/: an archive changed after its sum
# /tmp/weft-e2e/gh/github/getzola/zola/releases/download/v0.21.0/zola-v0.21.0-x86_64-unknown-linux-gnu.tar.gz
# /tmp/weft-e2e/gh/github-api/repos/getzola/zola/releases/tags/v0.21.0 (its digest) and v0.15.0 ("digest": null)
WEFT_GITHUB_RELEASES=file:///tmp/weft-e2e/gh/github WEFT_GITHUB_API=file:///tmp/weft-e2e/gh/github-api weft-agent ...
$W projects create vhugo --repo acme/vhugo         # hugo.toml (baseURL) and content/_index.md, nothing else
$W env set vhugo HUGO_VERSION 0.139.0 && $W deploy vhugo
$W deployments list vhugo && $W deployments logs vhugo <rev> && r vhugo.weft.localhost /
ls /tmp/weft-e2e/data-a/toolchains/hugo/0.139.0/bin
$W projects create vzola --repo acme/vzola         # config.toml (base_url) and content/_index.md
$W env set vzola ZOLA_VERSION 0.15.0 && $W deploy vzola
$W env set vhugo HUGO_VERSION 0.140.0              # deploys production again
$W env set vzola ZOLA_VERSION 0.21.0 && $W deploy vzola
$W env set vzola ZOLA_VERSION latest
```

Last run 9 December 2026: vhugo said "runs on Node 26.14.0 with npm and Hugo 0.139.0", its log "Hugo 0.139.0, fetched
from /tmp/weft-e2e/gh/github" then `$ hugo --gc`, run in `/weft/build`, and it served "Hello from Hugo on Weft"; the
server kept `toolchains/hugo/0.139.0/bin/hugo` alone, not the archive's README. vzola at 0.15.0 failed with "Zola 0.15.0
cannot be checked: GitHub keeps no digest of zola-v0.15.0-x86_64-unknown-linux-gnu.tar.gz and Weft pins no sum of it",
and nothing of it was kept. Hugo 0.140.0 failed with "hugo_extended_0.140.0_linux-amd64.tar.gz does not match
hugo_0.140.0_checksums.txt", nothing of it was kept, and production went on serving 0.139.0's revision. vzola at 0.21.0
ran `zola build` and served "Hello from Zola on Weft", saying "with npm and Zola 0.21.0". With `latest` it failed with
"ZOLA_VERSION is `latest`, which is not a version: Weft reads a release as three numbers, as 0.19.1", and production
kept 0.21.0.

### 137. Jekyll and Middleman

A Jekyll or Middleman site builds on Ruby's official image, pinned by its digest (decision 0158). The agent pulls it
once with buildah into its data directory and keeps its filesystem; each command of such a build runs in a container
whose root is that filesystem, read-only. The image and the gems come from Docker Hub and rubygems.org through this
sandbox's proxy, as a server reaches them.

```sh
# acme/vjekyll: Gemfile (gem "jekyll", "~> 4.3"), _config.yml (destination: out), _layouts/default.html, index.md
# acme/vmiddle: Gemfile (gem "middleman", "~> 4.5"), config.rb, source/index.html.erb
grep "Ruby's system" $WEFT_E2E/agent-a.log       # Jekyll and Middleman sites build on Ruby's system image="docker.io/..."
$W projects create vjekyll --repo acme/vjekyll && $W deploy vjekyll
$W deployments list vjekyll && $W deployments logs vjekyll <rev> && r vjekyll.weft.localhost /
$W deploy vjekyll                                # again: the image kept, no gem installed
$W projects create vmiddle --repo acme/vmiddle && $W deploy vmiddle && r vmiddle.weft.localhost /
$W deploy vjekyll --branch probe                 # a buildCommand that prints what the build sees
```

Last run 9 December 2026. The first deploy pulled the image ("Ruby's system, docker.io/library/ruby:3.3.14-bookworm,
pulled") and ran `bundle install`, which failed: "Could not verify the SSL certificate for https://rubygems.org/...".
The agent's settings name this sandbox's proxy certificates in `/root/.ccr`, and the image keeps `/root` to root alone
(0700), so the build, run as nobody, could not reach the file shown to it at the server's path. A build on a system is
now shown each certificate file at `/weft/certificates/<n>.pem`, and `SSL_CERT_FILE` and `NODE_EXTRA_CA_CERTS` name it
there. Then: "kept on this server", `bundle install` installed 36 gems in 20 s, compiling bigdecimal, eventmachine,
http_parser.rb and json, `jekyll build` wrote `/weft/build/out`, the deployment said "the router, serving the files in
`out`", and the router answered "Hello from Jekyll on Weft" and "Built by Jekyll 4.4.1". A third deploy installed no gem
("Bundle complete! ... 36 gems now installed" in 2 s). vmiddle installed 52 gems, compiling sassc (55 s), ran
`bundle exec middleman build`, which wrote `build/index.html`, and the router answered "Hello from Middleman on Weft",
"Middleman 4.6.3". The probe branch's build ran as `uid=65534(nobody)` on "ruby 3.3.14", read `SSL_CERT_FILE` at
`/weft/certificates/0.pem`, found no `/etc/weft` and no `/home/user`, got "Read-only file system" for `/usr/bin`, and of
`/tmp/weft-e2e` found only the folders leading to its own home in the project's cache, not the agent's token. Its `PATH`
was `/weft/build/node_modules/.bin:/weft/build/vendor/bin:/weft/build/vendor/bundle/ruby/3.3.0/bin` then the standard one.

### 138. Functions in `api/` on Bun

A site's functions in `api/` that ask for Bun (`bunVersion` in vercel.json, or `engines.bun` in package.json) run on
Bun, fetched beside the package manager, in Weft's function host started by `bun` (decision 0159). The Bun is the newest
on the npm registry (`@oven/bun-linux-x64`), through this sandbox's proxy as a server reaches it.

```sh
# acme/vbunfn: index.html, vercel.json { "bunVersion": "1.x" }, api/hello.ts and api/users/[id].ts (TypeScript, reading
#   Bun.version), api/echo.ts (answers the JSON body it was sent), api/_lib/greet.ts; no package.json
# acme/vbunfnpkg: package.json { "engines": { "bun": "1.x" } }, api/who.js
# acme/vbunsite: index.html and vercel.json { "bunVersion": "1.x" }, nothing else
$W projects create vbunfn --repo acme/vbunfn && $W deploy vbunfn && $W deployments list vbunfn
r vbunfn.weft.localhost '/api/hello?name=Ada' && r vbunfn.weft.localhost /api/users/7 && r vbunfn.weft.localhost /
r vbunfn.weft.localhost /api/hello.ts && r vbunfn.weft.localhost /api/_lib/greet.ts
curl -s --noproxy '*' -H 'Host: vbunfn.weft.localhost' -H 'content-type: application/json' -d '{"items":2}' \
  http://127.0.0.1:8080/api/echo                 # and a body cut short: 400
$W projects create vbunfnpkg --repo acme/vbunfnpkg && $W deploy vbunfnpkg && r vbunfnpkg.weft.localhost /api/who
$W projects create vbunsite --repo acme/vbunsite && $W deploy vbunsite && $W deployments list vbunsite
ps -eo user,args | grep function-host
```

Last run 9 December 2026. vbunfn said "runs on Node 26.14.0 with npm and Bun 1.4.5" and ran the functions
api/users/[id], api/echo and api/hello, with no warning. `/api/hello?name=Ada` answered "Hello, Ada, from Bun 1.4.5",
`/api/users/7` `{"id":"7","bun":"1.4.5","pid":7,"runtime":"node"}` (Bun names itself `node` in `process.release`),
`/` the site's `<h1>Functions on Bun</h1>`, `/api/hello.ts` the function ("Hello, stranger, from Bun 1.4.5"), not its
source, and `/api/_lib/greet.ts` "Not found.". `/api/echo` answered `{"got":{"items":2},"on":"Bun 1.4.5"}`, and 400 for
a body cut short. vbunfnpkg's `/api/who` answered `{"bun":"1.4.5","node":"26.3.0"}`, with Bun 1.4.5 in its running line.
vbunsite served `<h1>Only files</h1>` with the warning "Weft runs a server made for Vercel, Nitro's, or the functions in
api/ on Bun; this app serves its files". `ps` showed `nobody bun .weft/function-host.mjs` for both function deploys.

### 139. Build output functions on Bun

A Build Output API function whose `.vc-config.json` names `runtime: "bun1.x"` runs on Bun, and the output's Node
functions beside it on Node (decision 0159). Bun is fetched once the build has run, beside the package manager.

```sh
# acme/vbunout: package.json whose build runs build.sh, which writes .vercel/output: index.html, and api/runtime and
#   api/again (bun1.x) and api/node (nodejs22.x), each answering {path, on: "Bun <version>" or "Node <version>", pid}
# acme/vbunoutall: the same, with api/runtime and api/other both bun1.x
$W projects create vbunout --repo acme/vbunout && $W deploy vbunout && $W deployments list vbunout
for path in / /api/runtime /api/node /api/again; do r vbunout.weft.localhost $path; done
ps -eo user,pid,args | grep function-host
ls -la /proc/<the Bun child>/root/tmp/weft-bun-*/          # the socket's folder, in the app's own /tmp
kill <the Bun child>; ls /proc/<the Node host>/root/tmp/   # the folder goes with it
r vbunout.weft.localhost /api/runtime                     # a new Bun answers
$W projects create vbunoutall --repo acme/vbunoutall && $W deploy vbunoutall && $W deployments list vbunoutall
for path in / /api/runtime /api/other; do r vbunoutall.weft.localhost $path; done
```

Last run 9 December 2026. Both said "runs on Node 26.14.0 with npm and Bun 1.4.5" and listed their functions, with no
warning. vbunout's `/` served `<h1>Output on Bun and Node</h1>`; `/api/runtime` and `/api/again` answered "Bun 1.4.5"
from the same process (pid 15 in the app's container), `/api/node` "Node v26.14.0" from the host (pid 7). `ps` showed
`nobody node .weft/function-host.mjs` and, from the first Bun request, `nobody bun /weft/build/.weft/function-host.mjs`.
The socket was `functions.sock` in `/tmp/weft-bun-Pa3hLU`, `drwx------ nobody`, in the app's own `/tmp`; once that
Bun was killed the folder was gone, and the next `/api/runtime` answered "Bun 1.4.5" from a new process (pid 23) with a
new folder. vbunoutall's functions both answered "Bun 1.4.5" from one `nobody bun .weft/function-host.mjs` (pid 7),
with no Node process. The features left no `weft-bun-*` folder in the agent's `/tmp`, the process runtime stopping
each app with `TERM`.

### 140. `weft login` in Chrome

Browsers hold a form's redirects to the page's `form-action` as well as the form's own request, so the CLI's sign-in
page, whose form is answered by a 303 to the CLI on `127.0.0.1`, names that one port in its policy (decision 0120).

```sh
WEFT_CONFIG_DIR=<a folder of its own> weft login --no-browser   # prints the page to open
# Chrome (Playwright): the page, the GitHub stand-in as octocat, then "Sign the CLI in"
WEFT_CONFIG_DIR=<the same folder> weft whoami
```

Run on 2026-12-09 against the stack's control plane, restarted on the fixed binary with its environment as it was.
With octocat not a member, Chrome followed the redirect to the CLI, which said octocat is not a member and how to add
them (exit 4). Added with `$W members add octocat`, the second run's Chrome landed on the CLI's "Signed in as octocat.
You can close this tab", the console held nothing the policy refused, the CLI said its token is kept for 90 days, and
`weft whoami` answered "octocat (a member of this team)". octocat was removed again, after which the kept token was
refused. Before the fix, the same page in Chrome logged "Sending form data to '.../v1/auth/cli' violates the following
Content Security Policy directive: "form-action 'self'"" and the CLI heard nothing.

Walked again on 2026-12-22, once the button goes through GitHub (decision 0013): "Sign the CLI in", then the stand-in,
whose heading is "Choose an account" when it was asked for the picker. Signed out, Chrome went to it twice, and the CLI said
"Signed in as octocat". Signed in as octocat, with monalisa typed there: "octocat asked, and GitHub says that you are
monalisa. Nothing was granted.", the CLI still waited, the browser was still octocat's, and the same page confirmed as
octocat then signed the CLI in. What the button is answered names neither GitHub's address nor the CLI's, and a script's
`fetch` of where it goes on to is an opaque redirect. A CLI that sends no challenge went through GitHub too, and
"stranger", on no team, was told so as before (exit 4).

Walked again on 2026-12-23, once the CLI's answer left every page: a page of Weft's own origin opened the sign-in window
and read its address, its text and its timings every millisecond. It read "Back to the command line" and neither the code
nor, without a challenge, the token, though the CLI's `127.0.0.1` address, reached by the 303 of
`/v1/auth/github/confirmed`, carried them. The CLI said "Signed in as octocat" both times.

### 141. MCP from the control plane, signed in in the browser

An MCP client connects to `/v1/mcp` by its address and signs in with OAuth to a callback on the person's own machine
(decision 0161). The client's part is done here as MCP's authorization spec has a client do it, and the person's in
Chrome.

```sh
curl -X POST $CP/v1/mcp -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}'   # 401, WWW-Authenticate names the metadata
curl $CP/.well-known/oauth-protected-resource/v1/mcp; curl $CP/.well-known/oauth-authorization-server
curl -X POST $CP/oauth/register -d '{"client_name":"...","redirect_uris":["http://127.0.0.1/callback"]}'
# a listener on 127.0.0.1:<port>; Chrome (Playwright) opens /oauth/authorize?... with an S256 challenge and a state,
# signs in through the GitHub stand-in as octocat, and presses Allow
curl -X POST $CP/oauth/token -d 'grant_type=authorization_code&code=...&code_verifier=...&...'
curl -X POST $CP/v1/mcp -H "Authorization: Bearer <token>" -d '<initialize, tools/list, tools/call whoami>'
claude mcp add --transport http weft $CP/v1/mcp && claude mcp get weft    # in a config folder of its own
```

Run on 2026-12-09 against the stack's control plane, restarted on this build with its environment as it was, octocat
added with `$W members add octocat`. The 401 named `/.well-known/oauth-protected-resource/v1/mcp`, whose resource
was `http://127.0.0.1:4700/v1/mcp`, signed in at the control plane; the server's metadata named the three endpoints
and `S256`. Registration answered 201 with a `wmc1.` client id. Chrome's first stop was the GitHub stand-in; after it,
the consent page said "A program on your computer, calling itself Hand-run client, asks to act as octocat on this Weft
control plane ... Your browser will hand it over at 127.0.0.1:36361", with no sideways scroll at 390 px and nothing in
the console refused by its policy. Allow sent Chrome to the listener's `/callback` with `code` and `state`, the state
as sent. The exchange answered 200, a Bearer token for 7775999 s, `Cache-Control: no-store`, and the same code a
second time 400 `invalid_grant`. With the token, `initialize` (asking 2025-11-25) answered 2025-11-25, the
initialized notification 202, `tools/list` 91 tools, `whoami` `{"login": "octocat", ...}`, `list_projects` the
team's seven projects, and the same `initialize` with `Origin: https://evil.example` 403. Claude Code, given the
address with no token, listed it as "! Needs authentication"; it refuses to read a server's JSON from stdin inside a
Claude Code session, so the token was not handed to it, and never went on a command line. With octocat removed, a
`ping` with the token answered 401. The control plane's log held nothing of the code or the token.

Run again on 2026-12-23, once full access went through GitHub. Chrome, signed out, signed in as octocat and pressed "Allow"
with "Do everything you can": the stand-in asked which account it was, and the listener had heard nothing yet. As octocat,
the listener got the code with its own state; it was exchanged once (`scope` `team`), and `whoami` and `create_project`
worked. As "monalisa", Chrome stayed on "Not confirmed: octocat asked, and GitHub says that you are monalisa" and the
listener heard nothing. "Read every project" went from the button straight to the listener (`scope` `read`, and
`create_project` refused), and "Deny" with everything chosen gave `access_denied` at once. A client at claude.ai's address,
let do everything, was sent its code there after GitHub (Chrome had no internet, so the address was read and not opened).
The page and the refusal scroll sideways at neither 1280 nor 375 px, and the logs held no code and no token.

### 142. Every app in a network of its own

Each app process, build and one-off command runs in a network pasta makes for it (decision 0166): it reaches its own
port, the internet (through the server's proxy, where it has one) and DNS, and nothing else on the server's loopback.

```sh
# two projects from acme/isoprobe, a Node server whose /fetch?url=... curls the URL from inside the app
r isoa.weft.localhost /port; r isob.weft.localhost /port
r isob.weft.localhost "/fetch?url=http://127.0.0.1:<isoa's port>/"     # and the router, the control plane, itself
$W run isob 'curl ... 127.0.0.1:<each port>; curl https://registry.npmjs.org/-/ping; getent hosts ...'
$W deploy isodeps                                                       # a pnpm build, on the agent's proxy
tools/vm-test.sh build && tools/vm-test.sh ubuntu-24.04                 # an installed server: the runtime service's apps
```

Run on 2026-12-09 on the stack, its agent restarted on this build, the two apps left running from the agent before it
(their containers and networks outlive it). Both answered through the router, on ports 26110 and 28702. From inside
isob, isoa's port on `127.0.0.1` was refused at once, and on the server's own address timed out; the router
(`127.0.0.1:8080`) and the control plane (`127.0.0.1:4700`) were refused; its own port answered 200, and
`https://registry.npmjs.org/-/ping` 200 through the sandbox's proxy. `weft run isob` was refused on both apps' ports,
its own production's too, the router and the control plane, reached the registry (200), resolved its name, and showed
`nameserver 169.254.1.1` as its resolver. `isodeps` built and went ready, `pnpm install` in its container starting
from what production's last build kept (nothing to download). The 24.04 VM, where the agent is not root and the
runtime service runs the apps, first failed: every app's start read as "another program listens on port ...", three
ports, then the job failed, since the service never said whether an app listened inside its network and the agent's
own check met pasta's forward. With the service asked, the same run passed: the app answered through the router 4.0 s
after its deploy, from a container held to its limits, froze after a quiet minute and woke 3.2 s after a visitor
asked. Inside a network pasta made there, a DNS query to `169.254.1.1` got the 12 answers the server's own resolver
(systemd-resolved's, on `127.0.0.53`) gives, though 24.04's pasta says "Couldn't get any nameserver address".

Run again on 2026-12-09 with the stack's router restarted on `23f0801`, which opens new connections to an app no
faster than it takes them: isoa and isob answered through it, and from inside isob, isoa's port, the router and the
control plane were refused at once while its own port answered 200. isoa set to `--freeze-production 1` was frozen
(`weft deployments list isoa` said so), and fifty visitors asking at once woke it: all fifty answered 200 by the app,
p50 0.32 s, p95 0.36 s, the slowest 0.37 s. isoa was put back to `default` afterwards.

### 144. A team's apps call each other by name

An app calls another of its team's projects at `http://<project>.internal` (decision 0167): the agent gives each running
revision a caller port the router listens on, forwards the app's port 80 to it, and shows the app a hosts file naming
the team's projects. The router lets a call in only within one of the team's networks, and tells the target who called.

```sh
$W projects create front --repo acme/front && $W deploy front && ready front    # acme/front: /call/<project>/<path>
cat /tmp/weft-e2e/data-a/callers.json /tmp/weft-e2e/data-a/callers-held.json   # a port per revision, held by the router
r front.weft.localhost /hosts                    # the server's hosts, then <project>.internal for each of the team's
r front.weft.localhost /call/shop/caller         # 403 until front is in a network with shop
$W networks add shop front && r front.weft.localhost /call/shop/caller   # "called by team:...:project:front:..., checked"
r front.weft.localhost /call/billing/            # ENOTFOUND: no project of the team
$W access private shop on && r front.weft.localhost /call/shop/caller    # still 200; visitors get 404
$W deploy front --branch feature                 # its own port; its call 503 without shop's preview of feature
$W networks remove shop front && r front.weft.localhost /call/shop/caller   # 403, and once its minute ends:
$W logs shop | grep 'refused a call'             # "refused a call from front's production (front is in none of ...)"
```

acme/shop answers `/caller` with whom the router's `x-weft-caller` names, checked with the key the agent gave it, as
`/who` checks `x-weft-identity` (`tools/e2e/repos.sh`). Last run 10 December 2026: see row 144.

### 145. A call to an app on another of the team's servers

A call between a team's apps on two servers goes from the caller's router to the router of the server the called app
runs on, over TLS 1.3 at that router's HTTPS port, each router proving itself with its own key, which the routing
table names (decision 0167). The router that takes the call decides it again from its own table.

On `up.sh`'s stack, srv_a's router restarted with `WEFT_E2E_HTTPS=1`'s settings (HTTPS on 127.0.0.1:8443), and a
second agent, srv_b, started as `up.sh` starts srv_a but with its own data folder (`/tmp/wb-d`), `WEFT_MEMORY_MB=8192`
(so a new project lands on it), `WEFT_PUBLIC_ADDRESS=127.0.0.2` and `WEFT_ROUTER_URL=http://127.0.0.2:8080`, beside its
router on 127.0.0.2:8080 and 127.0.0.2:8443 with the same HTTPS settings.

```sh
$W projects create billing --repo acme/shop && $W deploy billing && ready billing   # placed on srv_b
r front.weft.localhost /call/billing/caller          # 403: front shares no network with billing (decided on srv_a)
$W networks add shop billing && r front.weft.localhost /call/billing/caller   # 200, crossed to srv_b
openssl s_client -connect 127.0.0.2:8443 -servername hop.weft.internal -tls1_3   # no certificate: refused
curl -H 'Host: billing.weft.localhost' -H 'x-weft-hop-caller: <front's revision>' http://127.0.0.2:8080/caller
                                                     # "called by no app": a visitor's header never reaches it
kill <srv_b's router> && r front.weft.localhost /call/billing/caller   # 503, at once; 200 once it is back
$W networks remove shop billing && r front.weft.localhost /call/billing/caller   # 403 within 2 s
$W logs billing | grep 'a call from'                 # srv_b's access log: "allowed a call from front's production ..."
```

Last run 10 December 2026: see row 145.

### 147. Related projects

A project's `vercel.json` names up to three of its team's projects in `relatedProjects`, by name, Weft id or the id an
imported project had on Vercel, and its build and app are given `VERCEL_RELATED_PROJECTS` as Vercel gives it (decision
0167): each one's production address, and the same branch's preview where one is ready. A private project has no
public address, so it is left out.

acme/relweb (`/tmp/weft-e2e/work/relweb`, made by hand for this run) depends on `@vercel/related-projects` 1.1.1; its
`build.js` writes what `withRelatedProject({ projectName: "front" })` says, and its `server.js` answers with what it says
then and now, and the variable itself. Its `feature` and `other` branches are its `main`.

```sh
$W projects create relweb --repo acme/relweb && $W deploy relweb && ready relweb   # warns of prj_nowhere
r relweb.weft.localhost /                       # front at https://front.weft.localhost, at build and run time
$W deploy relweb --branch feature && ready relweb   # front has a preview of feature
curl -H 'Host: feature--relweb.preview.weft.localhost' -H "x-weft-protection-bypass: $T" 127.0.0.1:8080/
                                                # front at https://feature--front.preview.weft.localhost
$W deploy relweb --branch other && ...          # front has none: the app's default, "preview":{}
$W access private front on && $W deploy relweb && ready relweb && r relweb.weft.localhost /   # []
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel storefront   # keeps prj_storefront
# vercel.json: ["front", "prj_storefront"], committed and deployed
r relweb.weft.localhost /                       # storefront at https://www.storefront.example
```

`$T` is a token from `weft bypass create relweb`. Last run 10 December 2026: see row 147.

### 148. A private project's crons and jobs

A private project has no public address, but its production's crons run and its background jobs are delivered as any
production's are (decision 0167): the agent sends them through its router with the server's local key, and the router
matches a private project's names for those requests alone.

```sh
$W access private shop on                       # acme/shop's vercel.json runs /api/tick every minute
r shop.weft.localhost /api/tick                 # 404 "No app is deployed at shop.weft.localhost."
curl -H 'Host: shop.weft.localhost' -H "x-weft-local-key: $(openssl rand -hex 32)" 127.0.0.1:8080/api/tick   # 404
$W logs shop | grep cron                        # "cron ... GET /api/tick answered 200", once a minute
$W jobs enqueue shop --path /api/email && $W jobs list shop    # done, 1 of 5
```

Last run 10 December 2026: see row 148.

### 149. A private project's pull request

The stack of flow 148, started again with `WEFT_GITHUB_TOKEN=stand-in` so the control plane comments in the GitHub
stand-in (`tools/e2e/github-prs.mjs`), shop private since flow 142.

```sh
git -C /tmp/weft-e2e/git/acme/shop.git branch feature/login main
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=31'
$W deploy shop --branch feature/login            # then wait for it to run
curl http://127.0.0.1:4701/_comments             # pull request #31's one comment
r feature-login--shop.preview.weft.localhost /   # 404
```

Last run 10 December 2026: see row 149.

### 150. A private project is not checked from outside

The stack of flow 149, the control plane restarted on this build, shop private since flow 142.

```sh
$W uptime shop     # three minutes on: the newest check is the one before the restart
$W uptime site     # a check every minute
```

Last run 10 December 2026: see row 150.

### 151. A private project shows the address its networks reach

The stack of flow 150, on this build, shop private since flow 142, `weft members add octocat` once.

```sh
$W projects list               # shop: http://shop.internal
$W projects get shop --json    # "url": "http://shop.internal", "private": true
$W deployments list shop       # each row's URL: http://shop.internal
$W uptime shop                 # says it is private, and nothing checks it from outside
```

Then in Chrome at 127.0.0.1:4700, signed in with the GitHub stand-in as octocat, at 1280 and 390 wide: the projects
list, shop's page, its Deployments and its Domains tab.

Last run 10 December 2026: see row 151.

### 152. The Access tab makes a project private or public

The stack of flow 151, on this build, shop private and storefront with the custom domain `www.storefront.example`. In
Chrome at 127.0.0.1:4700, signed in with the GitHub stand-in as octocat, at 1280 and 390 wide, open shop's Access tab
and, between each step, ask the router for shop as a visitor:

```sh
curl -s -o /dev/null -w '%{http_code}\n' -H 'Host: shop.weft.localhost' http://127.0.0.1:8080/   # 404 while private
```

Press "Make public" (marked for a person to confirm), read the row and the header, ask the router (200); press "Make
private", read them again, ask the router (404). Then press "Make private" on storefront's Access tab: it is refused,
with why.

Last run 10 December 2026: see row 152.

### 153. The Networks page

The stack of flow 152, on this build, front, shop and site in the network `shop`. In Chrome at 127.0.0.1:4700/networks/,
signed in with the GitHub stand-in as octocat, at 1280 and 390 wide, change the networks on the page and, after each
change, have front call shop through the router (acme/front's `/call/<project>/<path>`, flow 144):

```sh
curl -s -H 'Host: front.weft.localhost' http://127.0.0.1:8080/call/shop/caller   # "shop answered 200: called by ..." or 403
```

Take front out of `shop` (403); make `pair` with "New network", put front and shop in it (200); let its previews reach
production; delete it, typing its name (403); put front back in `shop` (200). Then read front's Access tab, follow "See
networks", and find the link to the page under the list of projects.

Last run 10 December 2026: see row 153.

### 154. Requests held for apps a server is starting again

After a restart of the server, nothing listens where the agent before had its apps, and the router still holds those
ports (decision 0034). The agent leaves them out as its first step and sends what its runtime runs once it can ask; the
router holds a request for an app with no replica as it would for a wake. On `up.sh`'s stack, with a request to front
through the router every 0.1 s, stop the agent and everything a restart stops:

```sh
kill -TERM <agent>; ss -ltnpH 'sport = :<front port>'   # pasta and the holder it starts: kill -KILL both
runc --root /tmp/weft-e2e/data-a/containers/state kill <front container> KILL
curl -s -H 'Host: front.weft.localhost' http://127.0.0.1:8080/   # 502 while no agent runs
```

Start the agent with the environment it had (`/proc/<agent>/environ`), and read its first lines, `upstreams.json`'s
times and what each request answered: held, then 200, with none answered 502 after the agent's first step.

Last run 10 December 2026: see row 154.

### 155. An app whose network ended starts again

pasta joins each app's network to the server's, and the holder it starts keeps its sockets, the app's port on the
server among them (decision 0166). With pasta gone the app reads as exited and starts again. On `up.sh`'s stack, with a
request to front through the router every 0.1 s:

```sh
ss -ltnpH 'sport = :<front port>'      # pasta and sleep, each holding the port
kill -KILL <pasta>                     # the holder left, as a crash of pasta leaves it
```

Read what each request answered, `upstreams.json`'s port for front, and `weft logs front`: front started again on
another port, the old one let go, and every request but one already on its way answered 200.

Last run 10 December 2026: see row 155.

### 156. Every SSH session in the audit trail

Every session Weft opens on a server is in the team's activity log, under whoever asked, as it begins (before anything
is sent) and as it ends, with what it was for and never what was handed over (decision 0016). With flow 53's sshd and
user, and the stack given a release (`WEFT_RELEASES_URL`):

```sh
weft servers connect 127.0.0.1 --port 2223 --user wefttest --keep-key   # or Weft gives the key up (decision 0251)
weft servers install <id> --password < password-file   # the password piped in, never on the command line
weft servers rotate-key <id>; weft servers revoke-key <id>
weft servers rotate-key <id>                             # with no key held: prints a command, opens no session
# with sshd stopped: rotate-key (exit 7); then, sshd back, the key added by hand: weft servers remove <id>
weft activity; weft servers diagnose <id>
```

Read each began and ended line, who and why, then grep every output, sshd's log, the control plane's log and the
activity table for the password and the agent token in the server's `agent.env`: neither is anywhere. In the dashboard,
install a second server with "Use a password instead" and read the Team page's Activity tab and Diagnose's file.

Last run 10 December 2026: see row 156.

### 157. A bucket that stops answering reads as degraded

Each server says whether the team's bucket answers it on every claim, and the control plane keeps since when, by its
own clock (decision 0169). On `up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, with moto on
127.0.0.1:5056 and a bucket `e2e-weft` in it (flow 24):

```sh
AWS_SECRET_ACCESS_KEY=x weft storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 \
  --bucket e2e-weft --access-key-id x
weft deploy site                     # the build and its cache reach the bucket
kill <moto's pid>; weft deploy site  # live from the server's disk; the bucket refused
weft storage show; weft servers diagnose srv_a
# moto again, the bucket made again: time how long until `weft storage show` no longer says Degraded
```

Read the Degraded line, the server, since when and why (a cause said once, naming every kind of call it stopped), the
same in the diagnosis and in `weft mcp`'s `show_storage`; then the build that waited sent once the bucket answers
(`weft logs site`) and the notice gone within about 80 s of the bucket coming back. Disconnecting the bucket clears it.

Last run 10 December 2026: see row 157.

### 158. The Servers page says a bucket stopped answering

The same outage as flow 157, read in the dashboard (decision 0169). On `up.sh`'s stack with the dashboard built from
this tree, moto on 127.0.0.1:5056 and its bucket `e2e-weft` connected:

```sh
kill <moto's pid>; weft deploy site   # the server finds the bucket gone
# open http://127.0.0.1:4700/servers/ as octocat, at 1280 and at 390 px
# moto again, the bucket made again: reload once `weft storage show` no longer says Degraded
```

Read the notice above the bucket: how many servers, each with since when (its title the clock time) and why, as `weft
storage show` says them; nothing scrolls sideways on a phone. Once the bucket answers, the notice is gone. With "Add a
server" and "Use another bucket" both open, and then "Servers Weft makes in your cloud", every button and field has a
name of its own.

Last run 10 December 2026: see row 158.

### 159. Replicas follow how an app answers

An app that answers one request at a time is given another replica before eight wait on it (decision 0170). On
`up.sh`'s stack with room on srv_a (`WEFT_E2E_MEMORY_MB=16384`), acme/queue (from `tools/e2e/repos.sh`) deployed as
`queue`:

```sh
for i in $(seq 12); do r queue.weft.test /calm; done     # one after another: the calm speed
jq '.replicas' /tmp/weft-e2e/data-a/apps.json              # by project and revision: count and learnt
for c in 1 2 3 4; do (end=$((SECONDS+5)); while [ $SECONDS -lt $end ]; do r queue.weft.test /who; done) & done; wait
jq '.answers, .peaks' /tmp/weft-e2e/data-a/load.json; pgrep -fc 'python3 server.py'
# a minute and more with nothing: one replica again; then 12 more one after another
```

Read the calm speed the agent keeps (`learnt.calm`, ten answers or more, the middle one about 100 ms), then, with four
waiting, the router's middle answer more than twice that, the target it learnt (`target_in_flight`, under eight), a
second replica listening and `/who` answered by both; after the burst, one replica again a minute on, the target kept
until calm answers on one replica forget it. The same burst at an app that answers several at once (front) learns
nothing and stays on one replica.

Last run 10 December 2026: see row 159.

### 160. A cloud's region and token checked on connect

Connecting a cloud account asks the provider where it makes Weft's size and whether it takes the token, before
anything is kept (decision 0171). On `up.sh`'s stack, whose control plane reaches the cloud stand-in for all three
providers:

```sh
GOOD=$(openssl rand -hex 16)   # the stand-in takes any token but one starting `bad-`
HCLOUD_TOKEN=$GOOD weft clouds connect hetzner --region fra1 --max-servers 2         # 3: the regions it has
DIGITALOCEAN_TOKEN=$GOOD weft clouds connect digitalocean --region fsn1 --max-servers 2
VULTR_API_KEY=bad-token weft clouds connect vultr --region ewr --max-servers 2      # 3: the key to make
HCLOUD_TOKEN=$GOOD weft clouds connect hetzner --region " NBG1 " --max-servers 2      # connected in nbg1
weft clouds connect --help | tail -4; weft clouds list
```

Read each refusal: a region the provider lacks names those it has; a refused token gives the provider's words, then
the token to make for that provider; nothing is listed after either. Then, signed in to the dashboard, open "Add a
server", "Servers Weft makes in your cloud", and pick each provider: the API token field's description and the
Region's placeholder follow it. Connect Hetzner in fra1 there and read the refusal in the form.

Last run 10 December 2026: see row 160.

### 161. Every job has a span and a telemetry event

A job's lines, on the control plane and the server, are found by its id, and its end reaches product analytics
(decision 0172). Start a PostHog stand-in, then the stack with the control plane pointed at it:

```sh
node tools/e2e/posthog.mjs 4712 /tmp/weft-e2e/posthog.jsonl &       # takes the key phc_e2e, refuses any other
WEFT_POSTHOG_HOST=http://127.0.0.1:4712 WEFT_POSTHOG_KEY=phc_e2e tools/e2e/up.sh && source tools/e2e/env.sh
$W projects create site --repo acme/site && $W deploy site
$W deploy site --branch no-such-branch                                 # fails: the branch is not there
$W run site "sleep 8; echo after the pause" &                          # pause the agent (kill -STOP) once it says
                                                                       # "taken", then kill -CONT it after 30 s
grep 'job{' /tmp/weft-e2e/cp.log /tmp/weft-e2e/agent-a.log
jq -c 'select(.event == "job.finished")' /tmp/weft-e2e/posthog.jsonl
```

Read each job's lines under its span on both sides: queued, handed to the server, how it ended, then its
`job.finished` with kind, outcome, attempts and seconds; the agent's "taken" and how it ended, and for the paused run
"not reported: the lease was lost". Each `job.finished` reaches the stand-in once, under the project's team, without
why a job failed.

Last run 10 December 2026: see row 161.

### 162. Weft's cookies kept to their hosts

Over HTTPS, Weft's own cookies carry the `__Host-` name, so a page on another host under the same domain can neither
set nor replace them, and a cookie planted under the plain name is never read (decision 0173). Start the stack with the
control plane on HTTPS, and srv_a's router serving it too, as a server with certificates does:

```sh
WEFT_PUBLIC_URL=https://localhost:4443 tools/e2e/up.sh && source tools/e2e/env.sh
node tools/e2e/https.mjs &                              # https://localhost:4443 to the control plane on :4700
grep 'previews at' /tmp/weft-e2e/cp.log                 # whether previews share a site with the apps or the dashboard
$W projects create shop --repo acme/shop && $W deploy shop --branch feature/login && ready shop
tools/e2e/cert.sh feature-login--shop.preview.weft.localhost && tools/e2e/cert.sh evil.preview.weft.localhost
pkill -x weft-router; cd /tmp/weft-e2e && WEFT_ROUTER_TLS_LISTEN=127.0.0.1:8443 WEFT_ROUTER_SCHEME=https \
  WEFT_ACME_DIRECTORY=http://127.0.0.1:9/directory WEFT_DATA_DIR=$PWD/data-a WEFT_ROUTER_LISTEN=127.0.0.1:8080 \
  nohup ~/weft/target/debug/weft-router >> router-a.log 2>&1 &
```

In Chrome (certificate errors allowed, as the stack's authority is its own): sign in to the dashboard at
https://localhost:4443 and read its cookie; open https://feature-login--shop.preview.weft.localhost:8443/, and read
each Cookie header Chrome sends it. In a second browser, open https://evil.preview.weft.localhost:8443/ and set
`document.cookie` to the first browser's preview session with `Domain=preview.weft.localhost`, under the plain name and
the `__Host-` one; then open the preview. Plant the dashboard's session as `weft_session` on `localhost` and open the
dashboard. Each planted cookie is sent and signs nobody in; Chrome refuses the `__Host-` one with a domain.

Last run 10 December 2026: see row 162.

### 163. A self-hosted Weft upgraded and put back

Running the self-host script again with `WEFT_VERSION` naming a release moves the control plane, this server's agent
and its router to it, newer or older, and no visitor is refused (decision 0175). It needs a fresh server, as the timed
part does, so it runs on GitHub's runners:

```sh
gh api -X POST repos/Weftsh/weft/actions/workflows/heavy.yml/dispatches -f ref=<branch> -f "inputs[suites]=timed"
```

Or on a fresh Ubuntu server of your own, from a checkout: `tools/timed-test.sh build && sudo tools/timed-test.sh
self-host`. Read each `timed (self-host, ...)` job's log: the time to upgrade and to go back, and how many visitors were
answered and not.

Last run 10 December 2026: see row 163.

### 164. The runbooks, walked through

What `docs/guide.md` ("Going back") and `docs/self-hosting.md` ("When something goes wrong") tell a person to do, done on
`up.sh`'s stack (`source tools/e2e/env.sh`), with a project whose repository takes a push (`$E/work/site`, pushed to
`$E/git/acme/site.git`):

1. Deploy twice, then `weft rollback <project>`: the build before serves within seconds, with no build. Push again:
   the new build is ready but production stays where it was rolled back to until `weft promote <project> <id>`.
2. `weft bypass create <project>` twice; `weft bypass revoke <project> <id>` of one: it is refused (401) on its next
   request, the other still opens the preview.
3. `weft access allow <project> share-links`, `weft share <project>`, open the link, then `weft access deny <project>
   share-links`: the link's cookie is refused within seconds.
4. `weft tokens create --name ci --project <project>`, use it, `weft tokens revoke <id>`: exit 4 on its next use.
5. With a visitor on production, stop the control plane and start it again with a new `WEFT_TOKEN`: the old token is
   refused, the agent calls in again, and every visitor is answered.

Last run 10 December 2026: see row 164.

### 165. The secret key changed at the control plane

A change of `WEFT_SECRET_KEY` (decision 0176), as far as the control plane goes today: what it seals, opened and sealed
again across its three phases. On `up.sh`'s Postgres (`:55432`), a database of its own (`CREATE DATABASE rekey`), with
`OLD` and `NEW` each `openssl rand -hex 32`, start `weft-control-plane` with `WEFT_DATABASE_URL` naming that database and,
each time from a stop (SIGTERM):

1. `WEFT_SECRET_KEY=$OLD`: make a project (with an `Idempotency-Key`), set a variable, read it back with `GET
   /v1/projects/<project>/env/values/production`.
2. `WEFT_SECRET_KEY=$OLD WEFT_SECRET_KEY_NEXT=$NEW`: it names both keys and reads the variable.
3. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: it counts what is under the key before, its pass says what it
   sealed again, and the variable reads back. Started so again, nothing is left.
4. `WEFT_SECRET_KEY=$NEW`: settled; the variable reads back.
5. `WEFT_SECRET_KEY=$OLD`: it does not start, and says how many values it cannot open and which variable would. With
   `WEFT_SECRET_KEY_LOST=1` it starts, and reading the variable says it does not open.

Then a server's key and an app's, with curl standing in for the agent, on a fresh database:

6. `WEFT_SECRET_KEY=$OLD`: connect a server (`POST /v1/servers`), take `WEFT_AGENT_TOKEN` from its install script, deploy,
   and claim the build with it (`POST /v1/agent/claim`); `SELECT id, keyed FROM servers` and `SELECT id, app_key FROM
   revisions` say which key each holds.
7. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: a claim with the old key answers with `x-weft-server-key`; a claim
   with that key answers without it, and the server's record follows each call. A new deploy's build records the new key;
   the first revision keeps the old.
8. `WEFT_SECRET_KEY=$NEW`: the old server key is refused (401), the handed one taken.

Then a real agent, on a fresh database, started (`umask 022`, a short data folder in `/tmp`) with `WEFT_SERVER_ID` and
the `WEFT_AGENT_TOKEN` its server's install script names, and left running while the control plane restarts:

9. `WEFT_SECRET_KEY=$OLD`: `servers.keyed` comes to the old key's id; no `server-key` in the agent's data folder.
10. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: `keyed` comes to the new key's id, and `server-key` holds the
    handed key, mode 0600.
11. `WEFT_SECRET_KEY=$NEW`: the server stays online; restart the agent, and `GET /v1/servers` shows it seen since. The
    install's key alone is refused there (401).

Then a router, on a fresh database, with curl as the agent: connect a server, allow share links (`POST
/v1/projects/<project>/access/allow` with `share-links`), deploy a branch, claim and report its build, put an
`index.html` and a `.deploy.json` where the router reads that revision's build, make a share link (`POST
/v1/projects/<project>/share`), and start `weft-router` with `WEFT_DATA_DIR` on that folder. Before each step's visit,
`GET /v1/agent/routes?server=<id>` with the server's key (the one it was handed, once it is) and write the answer to
the folder's `routes.json`; a visit is the link with the preview's `Host`, then `/` with the cookie it set:

12. `WEFT_SECRET_KEY=$OLD`: the table names `key` and no `keys`; the link opens the preview.
13. `WEFT_SECRET_KEY=$OLD WEFT_SECRET_KEY_NEXT=$NEW`: `keys` names both, the old first; the link opens it.
14. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: `keys` names both, the new first; the link made before opens
    it, and so does one made now.
15. `WEFT_SECRET_KEY=$NEW`: one key again; the link made before is refused (401), the one made since opens it.

Then `weft secret-key status`, with `WEFT_TOKEN` the control plane's own, on a fresh database, with curl as the agent: connect
a server, set a variable, deploy production and claim and report its build with the install script's key, then at each
phase run it once (and once with `--json`):

16. `WEFT_SECRET_KEY=$OLD`: settled on the old key's id. A team's agent token is refused (exit 4).
17. `WEFT_SECRET_KEY=$OLD WEFT_SECRET_KEY_NEXT=$NEW`: accepting the next key, with what is still under the old.
18. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: the server that has not called in and production's revision are
    listed, and it says to leave `WEFT_SECRET_KEY_BEFORE` set. Claim as the server with its key (handed a new one), then
    with that one; deploy production again and claim and report its build: nothing is left, and `may_end` is true.
19. `WEFT_SECRET_KEY=$NEW`: settled on the new key's id; `weft env pull` reads the variable back.

Started with no database and no key, it says the control plane keeps nothing past its own life.

Then `install/self-host.sh rotate-secret-key`, on a fresh database, run as root in a mount namespace of its own
(`unshare -m --propagation private`, a tmpfs on `/etc/weft` holding settings as the script writes them), with a
stand-in `systemctl` on `PATH` whose `restart weft-control-plane` stops the control plane it started and starts it again
from `/etc/weft/control-plane.env`, this build's `weft` on `PATH`, and curl calling in as the server every 2 s, keeping
any key it is handed and reporting what it claims. Set a variable and deploy production first; read which key each
setting holds by comparing, never printing:

20. With a `weft` from a release before the change on `PATH`: refused, the settings unchanged. An unknown command:
    refused.
21. Run it: `WEFT_SECRET_KEY` is a new key and `WEFT_SECRET_KEY_BEFORE` the old, every other line kept, mode 600; it
    names production's deployment and says to run it again.
22. Deploy production again, then run it again: it removes the key before and says the key is changed; `weft env pull`
    reads the variable back.
23. Add `WEFT_SECRET_KEY_NEXT` with a key of your own and restart: run it twice around a deploy, and that key is the one
    it ends on.

Last run 10 December 2026: see row 165.

### 166. A server stays online through a long build

A server's agent claims nothing while it builds, and renews the build's lease every ten seconds; each renewal counts as
its server calling in (decision 0074). On `up.sh`'s stack (`source tools/e2e/env.sh`), make a repository whose build
takes longer than a minute (`$E/work/slowbuild`, a `vercel.json` with `"buildCommand": "sleep 90 && echo built"` and
`"outputDirectory": "public"`, cloned bare into `$E/git/acme/slowbuild.git`), then:

```sh
$W projects create slowbuild --repo acme/slowbuild && $W deploy slowbuild
$W servers list            # every 5 s until the build is ready: srv_a online throughout
$W activity                # no "srv_a went offline"
```

Last run 11 December 2026: see row 166.

### 167. A failed server's apps start on another

Every control plane looks for failed servers every ten seconds. A server has failed when its agent has been quiet
for half a minute and its router answers nothing from outside; its apps then start on the team's other servers that
have room, and their names follow (decision 0177). A server only cut off from the control plane, its router still
answering, keeps them. Two servers on one machine show both. Run this build's control plane on Postgres with
`WEFT_DNS_LISTEN=127.0.0.1:5355` and `WEFT_DNS_PRIVATE_ADDRESSES=1`, then, for each server, an agent
(`WEFT_SERVER_ID`, a `WEFT_DATA_DIR` of its own, `WEFT_PUBLIC_ADDRESS`, `WEFT_ROUTER_URL=http://<address>:80`,
`WEFT_MEMORY_MB`) and a router (`WEFT_ROUTER_LISTEN=<address>:80`, the same data directory): srv_one at 127.0.0.1
with 2048 MB, and srv_two at 127.0.0.2 with 4096 MB, so a new app goes to srv_two. Deploy a Procfile app, and ask
every two seconds what each address answers for it and what the name server says:

```sh
$W projects create shop --repo acme/shop && $W deploy shop
curl -s -H 'Host: shop.weft.localhost' http://127.0.0.2/   # hello from shop
dig +short @127.0.0.1 -p 5355 shop.weft.localhost         # 127.0.0.2
kill -KILL $SRV_TWO_AGENT                                   # cut off: for a minute and more, nothing moves
# start srv_two's agent again; once it reads online, stop the whole machine:
kill -KILL $SRV_TWO_AGENT $SRV_TWO_ROUTER $(pgrep -P $SRV_TWO_AGENT pasta)
runc --root $SRV_TWO_DATA/containers/state kill <container> KILL
$W activity     # started shop's production again on srv_one: srv_two stopped answering
```

Stop the failed server's containers with it: on one machine, two servers' containers of the same app share a cgroup
by name, and a container left running keeps the other server from starting its own. Last run 11 December 2026: see
row 167.

### 168. A failed server's app with nowhere to go waits for a server the autoscaler adds

An app a failed server holds, that no other server of the team takes, waits for a server as a build placed nowhere
does: where the team has a cloud connected, the autoscaler adds one, and the next failover pass starts the app on it
(decision 0177). Set up as for 167, with srv_one at 127.0.0.1 (2048 MB) and srv_two at 127.0.0.2 labelled for
previews, the control plane started with `WEFT_HETZNER_API_URL` naming the cloud stand-in:

```sh
node tools/e2e/cloud.mjs 4792 &
$W servers label srv_two preview                  # no production; takes preview
$W projects create shop --repo acme/shop && $W deploy shop   # placed on srv_one
HCLOUD_TOKEN=e2e $W clouds connect hetzner --region fsn1 --max-servers 2
kill -KILL $SRV_ONE_AGENT $SRV_ONE_ROUTER $(pgrep -P $SRV_ONE_AGENT pasta)   # and its container, as a machine dies
$W activity     # autoscaler: added srv_… in hetzner … apps waiting for a server need 512 MB
# start an agent and router as the server it added, at 127.0.0.3, as its first boot would:
$W activity     # started shop's production again on srv_…: srv_one stopped answering
curl -s -H 'Host: shop.weft.localhost' http://127.0.0.3/
dig +short @127.0.0.1 -p 5355 shop.weft.localhost   # 127.0.0.3
```

Last run 11 December 2026: see row 168.

### 169. The offline entry says what became of a server's apps

The entry that tells a team its server went offline asks the server's router from outside first, as the failover pass
does, and reads what is still placed on it (decision 0177): a router that answers means a server only cut off, whose
apps keep serving; one that does not means a failed server, whose apps were started elsewhere or, where no other server
took them, stay on it. Set up as for 167, with shop on srv_two:

```sh
kill -KILL $SRV_TWO_AGENT          # cut off: its router still answers
$W activity     # srv_two went offline: its apps keep serving as they were, and deploys to it wait until it is back
# start srv_two's agent again; once it is back online, stop the whole machine as in 167:
$W activity     # srv_two went offline and its router does not answer: any apps it ran were started again on …
# then srv_one the same way, with no other server online:
$W activity     # srv_one went offline and its router does not answer: its apps stay on it until it is back, or …
```

Last run 11 December 2026: see row 169.

### 170. A failed server shows nothing stale

A server that has gone offline says nothing of what its apps were doing when it was last heard from, nor room for apps
it does not take: its last word may be younger than three minutes, and a failed server's apps run elsewhere (decision
0177). The dashboard says under its red badge what becomes of the apps still on it. Set up as for 169, with the
dashboard built (`pnpm --dir web/dashboard build`) and the control plane started with `WEFT_DASHBOARD_DIR` and GitHub's
sign-in pointed at `node tools/e2e/github.mjs 4791`:

```sh
# stop srv_two's whole machine as in 167, then:
$W activity       # started shop's production again on srv_one: srv_two stopped answering …
$W servers list   # srv_two offline, 0/4096 MB, no "1 running" and no room
# open /servers signed in as octocat, at 1280 and 390 px:
#   srv_two: "It takes no apps until it is back." / "Runs nothing", no room line
# kill srv_one's agent alone:
#   srv_one: "Its apps keep serving while its router answers, and start on the team's other servers if it stops. …"
```

Last run 11 December 2026: see row 170.

### 171. A failed server's activity says why its router was not reached

A server whose agent has gone quiet is judged failed only if its router does not answer from outside, and an address
Weft does not ask (a private one, other than the one `WEFT_UPTIME_VIA` names) is never asked: the activity says which
it was, in the probe's own words, never that a router did not answer when nothing asked it (decision 0177). Set up as
for 169:

```sh
$W deploy shop --branch main   # placed on srv_one (127.0.0.1), the only server
# start srv_two (127.0.0.2), then stop srv_one's whole machine as in 167:
$W activity   # started shop's production again on srv_two: srv_one stopped answering
              #   (… its router was not reached: 127.0.0.1 is a private or local address)
              # srv_one went offline and its router was not reached: any apps it ran were started again …
# stop srv_two's whole machine too:
$W activity   # srv_two went offline and its router was not reached: its apps stay on it until it is back, …
              #   its agent has not called for 1 minute; could not connect: Connection refused (os error 111)
```

Last run 11 December 2026: see row 171.

### 172. An app moving onto a server that fails starts on another

A move that has switched has placed its app on its target, so a target that then fails is a failed server like any
other: its app starts on another of the team's servers, and its move ends in the same compare-and-set, said before
the app (decision 0177). Set up as for 167 with a third server, srv_three at 127.0.0.3 with 2048 MB, started once shop
runs on srv_one, and srv_two given the most room so the drain takes shop there:

```sh
$W servers drain srv_one   # Moving shop from srv_one to srv_two.
$W servers list            # srv_one forwards its requests until its names point at srv_two
# stop srv_two's whole machine as in 167, then about half a minute later:
$W activity   # stopped moving shop's production from srv_one to srv_two (srv_two failed: …)
              # started shop's production again on srv_three: srv_two stopped answering
dig +short @127.0.0.1 -p 5355 shop.weft.localhost   # 127.0.0.3
```

Last run 11 December 2026: see row 172.

### 173. A server quiet as long as a failover waits says nothing of its apps

What a server said of its apps counts only until its agent has been quiet as long as a failover waits (decision 0177):
past that its apps may already run on another server, so it reads as running nothing while it is still online, and the
deployments read the app where it starts again. Set up as for 172 without srv_three, shop placed on srv_two:

```sh
$W servers list   # srv_two ... shop; 1 running
# stop srv_two's whole machine as in 167, then between half a minute and a minute later:
$W servers list            # srv_two online, 0/4096 MB, nothing running; srv_one shop; 1 running
$W deployments list shop   # running
```

Last run 11 December 2026: see row 173.

### 174. A busy production spreads to a quiet server, and leaves once calm

A production that keeps its server busy runs on a quiet server of the team as well, its names pointing at both, and
leaves it once calm (decision 0178). The stack with one processor per agent, so a busy app crosses the threshold, and
a second server on the next loopback address:

```sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh       # srv_a at 127.0.0.1
# srv_b: a second agent (WEFT_SERVER_ID=srv_b, WEFT_PUBLIC_ADDRESS=127.0.0.2, WEFT_RUNTIME=processes, its own
# WEFT_DATA_DIR) and its router on 127.0.0.2:8080 and :8443
$W projects create busy --repo acme/busy && $W deploy busy      # placed on srv_a
curl -H 'Host: busy.weft.localhost' http://127.0.0.1:8080/burn   # a worker thread spins until /calm
$W activity          # within about four minutes: spreading busy's production from srv_a to srv_b
$W servers list      # srv_b: busy (spread from srv_a); 1 running
$W deployments list busy                                         # running on srv_a and srv_b
# an A query for busy.weft.localhost to the control plane's name server, 127.0.0.1:5353: 127.0.0.1 and 127.0.0.2
curl -H 'Host: busy.weft.localhost' http://127.0.0.1:8080/calm   # and on 127.0.0.2:8080
$W activity          # about four minutes on: busy's production leaves srv_b
$W servers list      # srv_b: busy (spread from srv_a, leaving), and ten minutes on nothing
```

Last run 11 December 2026: see row 174.

### 175. The edge passes a spread production to each of its servers in turn

Under edge mode, a production spread across servers takes the edge's visitors on each of them in turn, and a spread
that starts or leaves takes none (decisions 0086 and 0178). The stack as for 174, a cloud connected to the Hetzner
stand-in, and the two servers Weft makes there run by hand on the next loopback addresses:

```sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh       # srv_a at 127.0.0.1
HCLOUD_TOKEN=e2e-hetzner $W clouds connect hetzner --region fsn1 --max-servers 2
$W servers create hetzner && $W servers create hetzner
# each a real agent (its WEFT_SERVER_ID, WEFT_PUBLIC_ADDRESS=127.0.0.3 or .4, WEFT_RUNTIME=processes, WEFT_CPUS=1, its
# own WEFT_DATA_DIR) and its router on that address's :8080 and :8443; on one machine, a local route for each of the
# two addresses with the other as its source, so each server reaches the other from its own address, and
# /usr/local/lib/weft/edge-addresses a script that does nothing
$W edge enable --cloud hetzner                     # held by the larger server, the other standing by
$W projects create hot --repo acme/busy && $W deploy hot        # placed on the larger server
# a certificate for hot.weft.localhost from the stack's authority in each router's certs folder, each router restarted
curl --resolve hot.weft.localhost:8443:127.0.0.4 https://hot.weft.localhost:8443/burn
$W activity          # within about four minutes: spreading hot's production to the other server
# connections through either edge server, one after another: answered by each server serving hot in turn
curl --resolve hot.weft.localhost:8443:127.0.0.4 https://hot.weft.localhost:8443/calm
$W activity          # about four minutes on: hot's production leaves the other server
# connections through either: all answered by the home, and ten minutes on the spread is gone
```

Last run 11 December 2026: see row 175.

### 176. A deploy rolls across a spread, and a failed home's spread becomes its home

A production spread across servers takes a new deploy server by server, each spread sending its visitors on until it
runs the new revision itself, and when its home fails, a serving spread becomes its home with nothing to build or
start (decisions 0039, 0177 and 0178). The stack as for 174, with no cloud:

```sh
WEFT_E2E_HTTPS=1 WEFT_CPUS=1 tools/e2e/up.sh       # srv_a at 127.0.0.1
# srv_b as for 174, at 127.0.0.2
$W projects create busy --repo acme/busy && $W deploy busy      # placed on srv_a
curl -H 'Host: busy.weft.localhost' http://127.0.0.1:8080/burn   # until busy spreads to srv_b (174)
# srv_b's agent started again with WEFT_GIT_BASE=http://127.0.0.1:9, so the repository is out of its reach
git push && $W deploy busy           # live on srv_a; srv_b's rebuild fails
curl -H 'Host: busy.weft.localhost' http://127.0.0.2:8080/       # answered by srv_a's process, sent on
$W deployments list busy             # running on srv_a; srv_b sending on (and the dashboard's project page)
# srv_b's agent started again with the stack's git base
$W deployments list busy             # after the next ten-minute round: running on srv_a and srv_b
# srv_a failed whole: its agent and router killed, its containers killed and removed
$W activity                          # within a minute: kept busy's production serving on srv_b, its home now
curl -H 'Host: busy.weft.localhost' http://127.0.0.2:8080/       # answered throughout, by the same process
$W servers list                      # srv_b: busy; srv_a, once started again, none of its old apps
```

Last run 11 December 2026: see row 176.

### 177. A failed server back within a minute is told offline, then back

A server whose apps a failover started elsewhere is told offline then, as an alert mailed to the team's confirmed
addresses, though its agent calls again before the minute that makes a server offline; it is told back once its agent
calls (decisions 0074, 0100 and 0177). The stack as for 176:

```sh
$W alerts add ops@example.test        # confirmed through the link in the relay's mail
# srv_b, running busy, shop and hot, failed whole: its agent, router and apps killed
$W activity                           # within 40 s: started each app again on srv_a, then srv_b went offline (38 s)
# srv_b started again, within the minute
$W activity                           # within half a minute: srv_b is back online after N s
ls /tmp/weft-e2e/mail                 # both mailed to ops@example.test
$W servers list                       # srv_a: busy, shop, hot; srv_b: none
```

Last run 11 December 2026: see row 177.

### 178. A request reaching a kept connection as the app closes it is sent again

An app server closes a connection it kept open once it has been idle a while, and a request the router sends on it
then is sent again on a new connection when its method may be repeated and it has no body; nothing else is. The
router before this build and this one, each with a data folder routing ka.weft.test to an app on 127.0.0.1:18090 and
a stand-in for the agent's socket that answers the router's hello:

```sh
python3 closer.py 18090 &       # answers each connection's first request, closes it as the next one arrives
WEFT_DATA_DIR=/tmp/wka WEFT_ROUTER_LISTEN=127.0.0.1:18080 weft-router &
for _ in $(seq 200); do curl -s -o /dev/null -w '%{http_code}\n' -H 'Host: ka.weft.test' http://127.0.0.1:18080/; done | sort | uniq -c
# before: 100 200, 100 502; this build: 200 200
for _ in $(seq 20); do curl -s -o /dev/null -w '%{http_code}\n' -H 'Host: ka.weft.test' -d order=1 http://127.0.0.1:18080/; done | sort | uniq -c
# both: 10 200, 10 502: a POST is never sent twice
```

Last run 11 December 2026: see row 178.

### 179. A slow client holds no connection open

A client that sends its request slowly, or never finishes it, is closed once it stops keeping up: 10 s for a TLS
connection's first bytes, 10 s more for its handshake, 30 s for each request's head on either listener, and 30 s for a
connection left idle between requests. A router with a data folder routing sl.weft.test to a static build, a
certificate for it kept in `certs/sl.weft.test.json`, and a stand-in for the agent's socket:

```sh
WEFT_DATA_DIR=/tmp/wsl WEFT_ROUTER_LISTEN=127.0.0.1:18180 WEFT_ROUTER_TLS_LISTEN=127.0.0.1:18443 weft-router &
python3 -I slow.py 18180 18443 sl.weft.test 60
# plain_silent: closed after 30.0 s           (before: still open after 60 s)
# plain_head_never_ends: closed after 30.0 s  (a header byte a second)
# https_silent: closed after 10.0 s           (before as well)
# https_hello_never_ends: closed after 10.0 s (the first 20 bytes of a ClientHello)
# https_handshake_never_ends: closed after 10.0 s
# https_head_never_ends: handshake in 0.0 s, closed after 30.0
# plain_idle_after_answer, https_idle_after_answer: answered, then idle: closed after 30.0
# plain_slow_but_whole: answered HTTP/1.1 308 Permanent Redirect after 5.7 s; https_asks_normally: 200 <h1>Slow</h1>
```

Last run 11 December 2026: see row 179.

### 180. No container reaches a cloud's metadata service

A cloud's metadata service, at 169.254.169.254 (and `fd00:ec2::254` on AWS, `fd20:ce::254` on Google Cloud), hands
whoever asks a Weft-made server's user data, with its agent key, or a brought server's instance credentials. Each
container's network refuses it, and an agent taking over apps an earlier one started refuses it to them as well. A
project whose build and server each try a TCP connect to it, nothing sent and nothing read:

```sh
cat ask.js       # net.connect({ host: "169.254.169.254", port: 80 }): prints "metadata reached" or the error's code
. tools/e2e/env.sh
$W projects create meta --repo acme/meta && $W deploy meta && ready meta
$W servers drain srv_b                     # meta moves to srv_a, whose apps run in runc
r meta.weft.localhost /                    # meta: metadata reached (the agent before this build)
$W run meta 'node ask.js'                 # metadata reached
kill -TERM <srv_a's agent>                 # 15:04:39, gone at 15:04:55; this build's agent started on the same folder
# meta's app, the same pid 20: "pid 20 metadata reached" at 15:04:56, then "pid 20 metadata EACCES" from 15:04:58
r meta.weft.localhost /                    # meta: metadata EACCES
$W run meta 'node ask.js'                 # metadata EACCES; DNS through 169.254.1.1 and registry.npmjs.org still answer
$W deploy meta && ready meta               # its build: metadata EACCES; its app: EACCES
nsenter --target <a holder> --net ip route # 14 "prohibit" routes in 169.254.0.0/16, and 169.254.0.0/16 dev eth0 kept
$W servers undrain srv_b
```

A server that runs apps as plain processes (`WEFT_RUNTIME=processes`) gives them no network of their own, and its apps
still reach the service (srv_b, above); decision 0179 says so.

Last run 11 December 2026: see row 180.

### 181. A server's install carries a key that works until its agent has its own

Every install (over SSH, the script `weft servers install-script` prints, a cloud server's first boot) carries an install
key, `wse1.`, which the control plane answers with the server's own key, `wsa1.`, in `x-weft-server-key`. The agent keeps
that in `server-key` in its data folder, mode 600, and calls with it from then on; once it has, its install's key, and
every one made before it, is refused (decision 0180). A control plane with no `WEFT_AGENT_TOKEN`, so agents call with
their servers' keys:

```sh
weft --json servers connect 127.0.0.1 --user root           # srv_07g90ebkrmr43029
weft servers install-script srv_07g90ebkrmr43029 > one.sh   # WEFT_AGENT_TOKEN=wse1.team_default.srv_….<stamp>.<signature>
WEFT_AGENT_TOKEN=<one.sh's key> WEFT_DATA_DIR=/tmp/w181a WEFT_RUNTIME=processes weft-agent &
stat -c %a /tmp/w181a/server-key                            # 600, a wsa1. key
curl -H "Authorization: Bearer <one.sh's key>" $CP/v1/agent/routes       # 401: "... has been used: the server has its own key now ..."
curl -H "Authorization: Bearer $(cat /tmp/w181a/server-key)" $CP/v1/agent/routes   # 200
# installed again: a new script, the agent stopped, server-key removed, the agent started with the new script's key
weft servers list                                           # online; every earlier install key 401
weft servers install-script srv_07g90ebkrmr43029 > nine.sh  # never run: its key 200 (handed the own key) until the agent next calls
```

A script made but never run keeps a key that works until a newer install of that server is used: the decision says so.

Since decision 0181 the server's own key and the install key open nothing on a call the agent's key pair did not sign,
so the plain `curl` calls above are now refused: flow 182 sends them signed.

Last run 11 December 2026: see row 181.

### 182. Each agent signs every call with a key pair of its own

An agent makes an Ed25519 key pair the first time it starts (the secret it is derived from kept in `call-key` in its
data folder, mode 600) and signs every call with it (`x-weft-call-key`, `x-weft-call-signature`): the method, the path,
the time, the body's SHA-256 and the `Authorization` header. The first signed call with an install key binds the install
to that pair; from then on the server's own key, and the install key, open nothing on a call another pair signed, an
unsigned call, or one signed more than five minutes from the control plane's clock (decision 0181). A control plane with
no `WEFT_AGENT_TOKEN`, and a recorder between it and the agent:

```sh
weft --json servers connect 127.0.0.1 --user root           # srv_hpvn5fxmzf9adzpv
weft servers install-script srv_hpvn5fxmzf9adzpv > one.sh   # a wse1. key; the script removes server-key and call-key
WEFT_AGENT_TOKEN=<one.sh's key> WEFT_DATA_DIR=/tmp/w182/a WEFT_RUNTIME=processes weft-agent &
stat -c %a /tmp/w182/a/server-key /tmp/w182/a/call-key      # 600 600
psql -c "select left(call_key, 12) from install_keys"       # ed25519:f87b
curl -H "Authorization: Bearer $(cat /tmp/w182/a/server-key)" -X POST $CP/v1/agent/claim   # 401: "... unsigned ..."
forge.sh /tmp/w182/a/server-key /v1/agent/claim "$body"     # 401: "... signed with another key pair ..."
forge.sh <one.sh's key> /v1/agent/claim "$body"             # 401: "... someone else may hold a copy of the install ..."
replay.py claim.json; replay.py claim.json path; replay.py claim.json body   # 200; 401; 401
# 335 s later: replay.py claim.json                         # 401: "... more than five minutes from ..."
cp /tmp/w182/a/server-key /tmp/w182/b/ && WEFT_DATA_DIR=/tmp/w182/b weft-agent &   # refused on every call, each logged
# installed again: a new script, the agent stopped, server-key and call-key removed, started with the new key
psql -c "select left(call_key, 12) from install_keys"       # ed25519:fbb2
WEFT_AGENT_TOKEN=<one.sh's key> WEFT_DATA_DIR=/tmp/w182/c weft-agent &   # 401: "... has been used ... install it again"
```

`forge.sh` signs a call as the agent does with a key pair made by openssl; `replay.py` sends the recorder's newest
claim again, as it was or with another path or a space before its body.

Last run 11 December 2026: see row 182.

### 183. A custom domain another team holds moves to the team that proves it

A domain another team's project holds is refused with the TXT record that proves it is the asker's: `_weft.<domain>`,
`weft-verify=` and 32 hex characters of an HMAC of the team and the domain under a key derived from the secret key.
Added again with the record in place, it moves by one compare-and-set from the project that held it (decision 0182).
A control plane on Postgres with a second team made as in flow 17, its resolver the DNS stand-in on :5364:

```sh
O() { WEFT_TOKEN=$(cat other-token) weft "$@"; }            # octocat, team_other
dns() { curl -s --noproxy '*' -XPOST http://127.0.0.1:4718/_stand-in/records -d "$1"; }
O projects create theirs --repo other/theirs && O domains add theirs www.shop.example.com
weft domains add shop www.shop.example.com                  # exit 6: "... TXT _weft.www.shop weft-verify=... for example.com"
dns '{"name":"_weft.www.shop.example.com","txt":["v=spf1 -all","weft-verify=<the value shown>"]}'
weft domains add shop www.shop.example.com                  # added; theirs has none; octocat's activity: "moved ..."
O domains add theirs www.shop.example.com                   # exit 6, another value: the operator's record proves nothing
dns '{"name":"_weft.www.shop.example.com","servfail":true}' && O domains add theirs www.shop.example.com   # exit 7
# restarted with a new WEFT_SECRET_KEY, the old one as WEFT_SECRET_KEY_BEFORE: a new value is shown, and works
```

Last run 11 December 2026: see row 183.

### 184. Browsers are told to use HTTPS alone

Every answer the router gives a visitor over HTTPS carries `Strict-Transport-Security: max-age=63072000`, as Vercel's
does for a custom domain, unless the deploy's headers or the app set their own; plain HTTP carries none. The control
plane carries it when its public address is HTTPS (decision 0183). A router on flow 179's site, whose deploy sets its own
header on `/own(.*)`:

```sh
WEFT_DATA_DIR=/tmp/w184 WEFT_ROUTER_LISTEN=127.0.0.1:18280 WEFT_ROUTER_TLS_LISTEN=127.0.0.1:18543 weft-router &
curl -sI --cacert chain.pem --resolve sl.weft.test:18543:127.0.0.1 https://sl.weft.test:18543/          # max-age=63072000
curl -sI --cacert chain.pem --resolve sl.weft.test:18543:127.0.0.1 https://sl.weft.test:18543/own/page  # the deploy's alone
curl -sI --resolve sl.weft.test:18280:127.0.0.1 http://sl.weft.test:18280/cart                       # 308, none
WEFT_LISTEN=127.0.0.1:4793 WEFT_PUBLIC_URL=https://cp.weft.test weft-control-plane &                    # max-age=63072000
WEFT_LISTEN=127.0.0.1:4793 WEFT_PUBLIC_URL=http://127.0.0.1:4793 weft-control-plane &                   # none
```

Last run 11 December 2026: see row 184.

### 185. Each caller of the API is held to a rate

The control plane holds each person or agent token, each team's people and agent tokens together, each app's own key
and each server's agent to a rate of its own, and answers a call over it `429 rate_limited` with `Retry-After`; the CLI
exits 9, and an agent waits and sends the call again, for up to a minute in all (decision 0184). The operator is never
held back. A control plane with low limits, and a recorder between it and the agent:

```sh
WEFT_API_LIMIT=ten/60 weft-control-plane                    # exit 1: "... is not requests in seconds ..."
WEFT_API_LIMIT=5/60 WEFT_TEAM_API_LIMIT=8/60 WEFT_SERVER_API_LIMIT=30/60 weft-control-plane &   # on :4790
WEFT_TOKEN=$(cat claude) weft deployments list shop         # five times: answered
WEFT_TOKEN=$(cat claude) weft deploy shop --branch fix/login   # exit 9: "... try again in 12 seconds"
WEFT_TOKEN=$(cat codex) weft deployments list shop          # three times, then exit 9: "... together"
WEFT_TOKEN=$(cat token) weft deployments list shop          # the operator: 20 of 20
weft servers connect 127.0.0.1 --user root; weft servers install-script <id>   # its agent sent through :4791
for i in $(seq 30); do weft jobs enqueue shop --path /api/email --attempts 1; done   # 189 held back, all answered
```

Last run 11 December 2026: see row 185.

### 186. One app cannot fill its server's disk

The agent keeps 10% of its disk's space and 5% of its inodes free (`WEFT_DISK_FLOOR`). Under the floor it removes the
builds no table routes, oldest first, then stops the app whose folder grew most, keeping its files; nothing new builds
or runs until there is room, and a deploy starts the new revision (decision 0185). A data folder on a small disk, and
an app that writes a megabyte a visit:

```sh
mount -t tmpfs -o size=48m tmpfs /tmp/w186/a                  # the server's data folder
WEFT_DATA_DIR=/tmp/w186/a weft-agent &                        # "keeps some of the disk ... space_percent=10 inodes_percent=5"
for i in $(seq 60); do curl -H 'Host: shop.weft.localhost' http://127.0.0.1:18680/; done   # 503 once under 10%
weft deployments list shop                                    # failed: "its server stopped it ..."
weft deploy shop                                              # failed while short: "... keeps 10% free ..."
rm <some of visits/>; weft projects update shop --production-branch v2; weft deploy shop   # v2 runs
touch -d '2 hours ago' <the old build's deploy.json>; dd if=/dev/zero of=/tmp/w186/a/ballast bs=1M count=14
```

Last run 11 December 2026: see row 186.

### 187. One share link revoked alone

Each share link made since decision 0186 carries an id inside what is signed, and the routing table names a project's
revoked links, so routers refuse one alone, in a browser that already opened it too, and let the project's others in.
The project's logs name the link each visitor came in by. A data folder on a small disk of its own, and shop's
`review` branch deployed:

```sh
weft share shop --branch review                     # exit 6 while share links are off
weft access allow shop share-links
weft share shop --branch review --days 2            # the link, and `weft share-links revoke shop shl_…`
weft --json share shop --branch review > a.json; weft --json share shop --branch review > b.json
curl -H "Host: <a.json's host>" "http://127.0.0.1:18780/.weft/share?link=…"   # 303 and a cookie; then / answers 200
weft share-links list shop                          # each link: branch, made by, runs out
weft share-links revoke shop <a.json's id>          # a's browser refused within seconds; b's still let in
weft share-links revoke shop <a.json's id>          # "already revoked ...: nothing changed."
weft share-links revoke shop shl_nothing            # exit 5
kill <router>; weft-router &                        # a still refused, b let in
weft logs shop | grep access                        # "allowed share link shl_… from ...", before and after the restart
```

Last run 12 December 2026: see row 187.

### 188. One share link revoked from the dashboard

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

Last run 12 December 2026: see row 188.

### 189. Production's own key rotated alone

Production's app key (`WEFT_TOKEN`) carries a generation from its first rotation (`wak2.`), and the control plane refuses
one older than its project's, so a leaked key is stopped alone: `weft app-key rotate` refuses the old key at once and
deploys production again so its app is given the new one; previews keep theirs, and a job already queued is delivered with
the key of the deploy that takes it (decision 0187). A control plane on Postgres, one server as for 187, and shop's app,
which queues a job with its own key at `/queue` and says which key each delivery carried:

```sh
weft app-key show shop                     # "... was never rotated. Production holds the key now in use."
curl -H 'Host: shop.weft.localhost' :18980/queue        # 200; its delivery: "own key"
weft app-key rotate shop                   # "... the old key is refused from now on ... Deploying production again (...)"
curl -H "Authorization: Bearer <the old key>" -d '{"path":"/api/email"}' $CP/v1/projects/shop/jobs   # 401
curl -H 'Host: shop.weft.localhost' :18980/queue        # the new deploy: 200, its delivery "own key"
weft jobs enqueue shop --path /api/queued-before --delay 20; weft app-key rotate shop   # delivered after, own key
weft rollback shop; weft app-key show shop # "Production holds a key rotated since, which is refused ..."; /queue 401
WEFT_TOKEN=<a previews token> weft app-key rotate shop  # exit 4; the app's own key on either route: 403
weft promote shop <the newest>; weft activity           # app_key.rotate, twice; MCP: get_app_key, rotate_app_key
```

Last run 12 December 2026: see row 189.

### 190. Production's key rotated from the dashboard

The project's Settings tab says on its last line what `weft app-key show` says, and rotates the key as `weft app-key
rotate` does, once the project's name is typed (decision 0187). A control plane on Postgres serving the dashboard, the
GitHub stand-in for sign-in, one server as for 189 and shop's app, deployed, with octocat a member:

```sh
node ui.cjs signin; node ui.cjs shot before  # "Production key · Never rotated. Production holds the key now in use."
kill -STOP <agent>                         # so the deploy that follows waits
node ui.cjs rotate                         # typed "shop", Rotate shop: "Rotated shop's production key: ..."
curl -H 'Host: shop.weft.localhost' :18990/queue        # 401 "shop's production key (WEFT_TOKEN) was rotated ..."
kill -CONT <agent>                         # the new deploy serves with a new key; /queue 200
node ui.cjs shot after                     # "Rotated by octocat 5 seconds ago. Production holds the key now in use."
weft app-key show shop --json; weft activity            # 2 rotations by octocat; app_key.rotate, twice
```

Last run 12 December 2026: see row 190.

### 191. A job's delivery sent again when the app closes a kept connection

Deliveries are at least once (decision 0057). An app that closes a connection it kept open as a request arrives on it
(Node closes one idle for five seconds) used to cost a job's delivery one of its attempts, before the app saw it, and a
backoff. The router sends this server's own delivery again on a new connection, with its payload; a visitor's POST,
whatever headers it carries, never. A control plane on Postgres, one server's agent and router, and shop, an app that
answers each connection's first request and closes it as the next arrives:

```sh
curl -H 'Host: shop.weft.localhost' :18991/              # 200 "connection 6 read 0 bytes": kept in the router's pool
weft jobs enqueue shop --path /api/email --payload '{"to":"ada"}' --attempts 2
weft jobs list shop      # "done, 1 of 2, answered 200" (the router before: "done, 2 of 2", 10 s later)
cat app.log   # connection 6: POST /api/email attempt 1, closed unanswered; connection 7: the same, answered 200
curl -X POST -H 'x-weft-job-id: bgj_forged' -d '{"to":"eve"}' -H 'Host: shop.weft.localhost' :18991/   # 502, once
```

Last run 12 December 2026: see row 191.

### 192. What a container may not ask the kernel for

A build runs code nobody at the team read, and under runc the kernel is the server's. Every container, app, build,
one-off command or cron, now refuses a new user namespace, `clone3`, io_uring, eBPF, the keyrings, `userfaultfd` and
`perf_event_open` (decision 0188), as a kernel without them would answer. A control plane on Postgres, one server whose
agent runs containers as root, and shop, whose release phase and web process each run a probe of those calls:

```sh
python3 -I probe.py      # as nobody on the machine: unshare(CLONE_NEWUSER) ok, keyctl ok, bpf EPERM, clone3 EINVAL
weft deploy shop
weft logs shop           # the release phase: unshare(CLONE_NEWUSER) EPERM, keyctl ENOSYS, bpf ENOSYS, clone3 ENOSYS
curl -H 'Host: shop.weft.localhost' :18992/   # the app: the same, "a thread started"
weft run shop "python3 -I probe.py"           # a one-off command: the same
grep Seccomp /proc/<app pid>/status           # Seccomp: 2, Seccomp_filters: 1
```

Last run 13 December 2026: see row 192.

### 193. A server's install checks Weft's signature

A server's first install used to check its release against `SHA256SUMS` fetched from the same place, so whoever
answered for that place could hand the server an agent of their own. The control plane now writes Weft's release key
into each install script, which checks `SHA256SUMS.sig` with it before it reads the sums (decision 0189). A control
plane built with a test key, a release served over HTTP, and the script's own release section run against it:

```sh
WEFT_RELEASE_PUBLIC_KEY=<hex> cargo build -p weft-control-plane -p weft-cli
weft servers connect 127.0.0.1 && weft servers install-script <id>   # fetch_release ... "<hex>", before tar -xzf
# the release as signed: went on; sums rewritten for another archive, or signed with another key: "is not signed with
# Weft's release key: nothing was installed"; no SHA256SUMS.sig: "has no SHA256SUMS.sig ..."; signed sums, other
# archive: "does not match ... SHA256SUMS"; a control plane built with no key: sums alone, and says so
```

Last run 13 December 2026: see row 193.

### 194. Refusals and secret reads in the activity log

The activity log kept changes only, so a team could not see an agent token trying what it may not, nor who read its
variables' values. A request the API refuses is now written down as refused, with why, once a minute for each caller
and operation, and so is every read of variables' values or of a server's install script (decision 0190):

```sh
weft tokens create --name claude --project shop          # an agent token for shop's previews
WEFT_TOKEN=<the agent's> weft env set shop API_URL https://api.example.com   # exit 4, three times
weft env pull shop --environment production              # as the operator
weft activity    # "... env.pull /v1/projects/shop/env/values/production", and "agent token claude (...) of the
                 # operator: env.set /v1/projects/shop/env/API_URL (refused)" once, with why on the next line
```

Last run 13 December 2026: see row 194.

### 195. Refusals and secret reads in the dashboard's activity log

The Team page's Activity tab reads each entry as a sentence. A request the API refused reads as what was asked, with a
red "refused" badge in place of "not done" and the refusal's words below it; a read of a project's variables' values or
a server's install script reads as one ("read shop's production variables"). With a control plane serving the dashboard
and an agent token for shop's previews refused a rollback, sign in and open Team, then Activity.

Last run 13 December 2026: see row 195.

### 196. The hosted plan through every standing, by Stripe's webhook

The billing port's contract had met only the stand-in, and nothing had shown that the control plane follows Stripe's
own webhooks as a plan changes. The vendors workflow's `stripe` job runs the contract and then this flow against
Stripe's test mode, its webhook forwarded by Stripe's CLI (decision 0125):

```sh
gh api -X POST repos/Weftsh/weft/actions/workflows/vendors.yml/dispatches -f ref=main -f 'inputs[vendors]=stripe'
# or, with Stripe's CLI, Node and Playwright (WEFT_PLAYWRIGHT) and Chrome (CHROME_PATH) on this machine:
WEFT_STRIPE_TEST_KEY=sk_test_... tools/stripe-test.sh   # each step of specs/features/stripe.feature, said as it holds
```

Last run 14 December 2026, against the stand-in only: see row 196.

### 197. Production while its server builds the preview that was promoted

`weft promote` of a preview builds its commit again as production's, on production's server (decision 0248). Production
goes on serving the deployment before until the new one answers, and where its build fails, by the project's rules as they
are now (decision 0036). The script starts a stack of its own on ports and in a folder that are its own, asks
production ten times a second (`tools/e2e/ask.py`) through a promote, a rollback, a build that fails and a project made
private meanwhile, prints what each command said and how every request was answered, and stops what it started:

```sh
BIN=target/debug W=/tmp/w-prom PORT=4830 tools/e2e/promoted.sh
AGENTS=<another build's folder> tools/e2e/promoted.sh             # its agents and routers beside this control plane
```

Every request but those to the private project should be answered 200, by the version before and then by the new one.

Last run 23 December 2026: see row 198.

### 198. A promoted preview's key

On `up.sh`'s stack, with acme/shop deployed to production and as a preview (decision 0248):

```sh
weft promote shop <the preview>            # "building feature/login again as production's, ..."
weft jobs enqueue shop --path /api/job; weft logs shop    # "... with its own key"
weft app-key show shop                     # "Production holds the key now in use."
weft app-key rotate shop                   # deploys feature/login again, not main
weft promote shop <a folder's preview>     # refused: "... no commit to build again as production's ..."
```

Last run 23 December 2026: see row 198.

### 200. Every app answers at the edge address while agents are cut off

The team's edge address with three servers, an app on each, while the agents of two of them cannot reach the control plane,
and while two of them are gone (decision 0086, and flow 74 for the rest of edge mode). `tools/e2e/edge.sh` starts from
nothing, on `up.sh`'s stack without srv_a (`WEFT_E2E_SRV_A=0`):

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
sudo env "PATH=$PATH" tools/e2e/edge.sh cut    # steps 1 to 4, about fourteen minutes
sudo env "PATH=$PATH" tools/e2e/edge.sh stop   # steps 1 and 5, about four
```

It needs root, `ip` (iproute2) and Postgres, wipes `$WEFT_E2E` first, prints each command and what came back, says `ok` or
`WRONG` of each thing that must hold, and exits 1 if one did not. `KEEP=1` leaves it all up, `tools/e2e/edge.sh down` stops
it.

- **The servers** are made with `weft servers create hetzner` in the stand-in, and each boots by the user data it was made
  with: its id, its install key and the unit's program that adds the edge address (`/usr/local/lib/weft/edge-addresses`,
  put on this machine for as long as the run lasts). Each is this build's agent and router in a network namespace of its
  own, with its own interface and address, 95.217.0.1 to 95.217.0.3, the router on 80 and 443. The addresses look public
  because Weft asks no router at one that is not (decision 0177); nothing sent to 95.217.0.0/24 leaves the machine
  meanwhile. `WEFT_E2E_CLOUD_NET=95.217.0` has the stand-in give them.
- **The edge address** is on every server's interface, and this machine routes it to one: with `WEFT_E2E_CLOUD_ROUTES=1` the
  stand-in sets that route as it is asked to assign the address, so a request goes where the stand-in says.
- **Certificates** are each router's own, from the ACME stand-in (`WEFT_E2E_ACME=1`), which with
  `WEFT_E2E_ACME_ROUTER=dns:80` asks for the proof where Weft's name server says the name is, as Let's Encrypt does. With a
  test authority's root (`WEFT_ACME_ROOT`) a router does not look a name up before it asks, so that check is not walked here.
- **Cutting an agent off** stops the relay (`tools/e2e/relay.mjs`) its server reaches the control plane through. **Stopping a
  server** kills its agent, its router and its apps.
- **The visitor** is 95.217.0.251, and asks each app over HTTPS once a second all the while (`tools/e2e/ask.py`). At the end
  `tools/lib/edge_requests.py` prints how each app was answered in each step. One request outside step 5 that did not get
  the app's own page is a `WRONG`, and so is a step in which an app was not asked at all. Step 5 stops two servers, so there
  the walk holds when each app must be back instead.

What each step shows, and what came back:

| Step | What came back | How long an app was not answered, and why |
| --- | --- | --- |
| 1. Edge mode on, all three agents calling | "every app answers at 95.217.0.54", held by server 2, server 1 standing by. All three servers have the address on their interface and have said that they pass for it; each has its own app's certificate and the previews' wildcard, and no other app's | Never: 21 of 21 requests for each app |
| 2. The agents of the holder and the standby cut off for four minutes, their routers running | The stand-in had the address at the holder, and the names pointed at it, at each look a second apart | Never: 240 of 240 |
| 3. They stay cut off | The third server took the address 5 minutes and 25 seconds after they were cut off: "agent has not called for 5 minutes". Its own agent was cut off at once. All three apps answered from the first request, and the address stayed for six minutes more in which no agent called | Never: 446 of 446 |
| 4. All three agents back | All online within a second. The address stayed at the third server for the two minutes looked at; another server stood by | Never: 121 of 121 |
| 5. From the start again: the holder and the standby stop | 35 seconds later failover started their apps on the third server, and 85 seconds after the stop that took the address: "went offline and its router was not reached" | The third's own app: 85 s, until the address had moved. The other two: 133 s. **48 s of that is a fault, #477**: the address was there and the apps ran, but the router had no certificate for them, as it had asked while the address still led to the dead holder, was refused twice, and waited |

In step 3 each app's own preview was asked too, without signing in, and must say 401. Once the agents are back,
`weft logs <app>` must have it for all three, two of them passed on by the third server: "refused a request with no session
or token from 95.217.0.251", the visitor's own address.

`edge.sh cut` must end with "everything held". `edge.sh stop` fails for #477 today, and must until that is fixed: it says
`WRONG` once, of "both answer over HTTPS within 20 seconds of running where the address is (issue 477)", and exits 1. Any
other `WRONG` is something new.

Last run 23 December 2026: see row 200.

### 203. Apps spread over three servers at the limit, and deploys that do not wait

A team whose cloud account runs all the servers its limit allows, two of them full and one empty (decision 0246), and what a
deploy waits for there (decisions 0094 and 0247). `tools/e2e/spread.sh` starts from nothing, on `up.sh`'s stack without
srv_a:

```sh
cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
sudo env "PATH=$PATH" tools/e2e/spread.sh evens     # steps 1 to 6, about forty minutes
sudo env "PATH=$PATH" tools/e2e/spread.sh labels    # step 7, about thirteen
sudo env "PATH=$PATH" tools/e2e/spread.sh deploys   # steps 4 to 6 alone, about three, the third server being empty
sudo env "PATH=$PATH" WEFT_E2E_PROFILE=v0.1.11 tools/e2e/spread.sh deploys   # the same of a release, unpacked in target/v0.1.11
```

It needs root, Postgres and port 80, wipes `$WEFT_E2E` first, prints each command and what came back, says `ok` or `WRONG` of
each thing that must hold, and exits 1 if one did not. `KEEP=1` leaves it all up, `tools/e2e/spread.sh down` stops it.
Nothing of Weft's is shortened: the walk waits the five minutes between two moves, and no app has to move twice, so the 24
hours an app rests never come into it.

- **The servers** are made with `weft servers create hetzner` in the stand-in, connected with `--max-servers 3`, and each
  boots with the id and the key it was made with: this build's agent and router at 127.0.0.1, .2 and .3
  (`WEFT_E2E_CLOUD_NET=127.0.0`), the router on port 80, 2048 MB each, which is four productions. Their apps and builds are
  plain processes (`WEFT_RUNTIME=processes`).
- **The bucket** is moto's, on :5056, as in flow 81.
- **The apps** are Node servers whose build says when it began and takes as long as the step wants: a minute for the long one.
  Seconds after `weft deploy` are counted to that line in the build's log, so they hold for any release.
- **The visitors** ask each app every second to the end (`tools/e2e/ask.py`): the first ones from when all of them are live,
  which is before the third server is made, a new one from when it is. They ask over HTTP, where Weft's DNS says the app is,
  looked up again once that answer has run out. Over HTTPS a move is not walked here (#610).

What each step shows, and what came back:

| Step | What came back |
| --- | --- |
| 1. A third server, empty, beside two with four productions each (2048/2048 MB); then `weft clouds scaling hetzner on` | cedar went from server 2 to server 3 within 25 seconds, and maple from server 1 five minutes later: 1536, 1536 and 1024 MB of 2048, no two servers 30 points apart. At no look was more than one move under way. `weft activity` had both, "autoscaler: moving cedar's production from srv_... to srv_...", "srv_... has 100% of its memory set aside and srv_... 0%: moving an app evens them out", and for maple 25% |
| 2. Every app asked every second, through steps 1 to 6 | 18,507 requests: 2,282 for each of the eight apps, 126 for oak and 125 for pine, the two that came in step 4. All 18,507 were answered 200 by the app's own page. The slowest took 9.5 s, to maple, and 9.3 s, to cedar: each held while its app changed servers. No other app had one over 30 ms |
| 3. Autoscaling on for half an hour more | Nothing moved, and `weft activity` had no other move |
| 4. `weft deploy oak` and `weft deploy pine` at the same moment, each build taking 20 s | oak was built and started on server 3, pine on server 2 |
| 5. `weft deploy birch` on server 1, a build of 60 s, and then `weft deploy elm`, which runs there too | elm's log: "built ahead on srv_... and kept in the team's bucket, for the server that runs it", server 2, and once birch was live, on server 1, "took the build from the team's bucket: nothing was cloned or built". Both answered v2, and both still ran on server 1 |
| 6. `weft storage disconnect`, and step 5 again | `weft deployments list elm`: "waiting for a server: srv_... is building birch, and this build is next in line. With a bucket connected (`weft storage connect`), srv_... could build it now". It was built on server 1 when birch's was done |
| 7. As step 1, the empty server labelled `preview` before autoscaling is on | Nothing moved in twelve minutes, over twice the wait between two moves, and `weft activity` had no move. All 5,808 requests to the eight apps were answered |

How long after `weft deploy` a build began, against v0.1.11, which has none of #320, #322 and #324:

| | This tree | v0.1.11 |
| --- | --- | --- |
| Step 4, from `deploys`: two servers with three apps each and one with none | 0.6 s and 0.6 s, on two servers | 0.5 s and 21.3 s: both on the empty server, one after the other |
| Step 4, from `evens`: three, three and two apps | 0.6 s and 0.6 s, on two servers | 0.5 s and 0.5 s, on two servers too, with eight apps deployed onto three servers: it does not even servers out itself |
| Step 5 | 0.5 s, on another server | 60.7 s, on its own once the long build was done |
| Step 6, no bucket | 60.3 s | 59.5 s |

On v0.1.11 `deploys` says `WRONG` three times, as it must: "they start on two servers", "it was built meanwhile" and
"server 1 built nothing of it".

Last run 24 December 2026: see row 203.

### 204. The control plane's own log lines in PostHog

An operator who turns it on goes from an error in PostHog to the line that says why, by its request id, and no value, name
or output of a customer's is in what was sent (decisions 0252 and 0262). Start a PostHog stand-in, then the stack:

```sh
node tools/e2e/posthog.mjs 4712 /tmp/posthog.jsonl &                    # takes the key phc_e2e, refuses any other
export WEFT_POSTHOG_HOST=http://127.0.0.1:4712 WEFT_POSTHOG_KEY=phc_e2e
WEFT_POSTHOG_LOGS=1 WEFT_POSTHOG_LOGS_LEVEL=info tools/e2e/up.sh && source tools/e2e/env.sh
grep PostHog /tmp/weft-e2e/cp.log                                       # where the lines go, and from which level
$W projects create site --repo acme/site && $W deploy site
$W deploy site --branch no-such-branch                                  # its build fails, and the log says why
DB=postgres://weft@127.0.0.1:55432/postgres
psql $DB -c 'ALTER TABLE env_vars RENAME TO env_vars_away'              # the database fails for variables
$W env set site SECRET_WORD zebrafinch; $W env list site
psql $DB -c 'ALTER TABLE env_vars_away RENAME TO env_vars'; sleep 6
jq -c 'select(.event == "$exception") | .properties.request_id' /tmp/posthog.jsonl
jq -c 'select(.log) | [.log.body.stringValue, .log.attributes]' /tmp/posthog.jsonl
grep -c -e zebrafinch -e no-such-branch /tmp/posthog.jsonl              # 0
```

Each `$exception` has a line "a request failed" with its `request_id` and why, and the line "failed" of the build has no
reason. Then stop the stand-in and deploy again: `weft` answers as fast, and `cp.log` says within seconds, and at most once
a minute, how many lines were dropped and why. Start the control plane with `WEFT_POSTHOG_LOGS=0`, and no log line comes;
with `yes`, and it does not start.

Last run 24 December 2026: see row 204.

### 206. A branch's preview removed by hand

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

Last run 24 December 2026: see row 206.

### 207. A new project's first deploy, on a server whose resolver does not know the name yet

A name Weft has published is asked a certificate for by the control plane's word, not by what the machine's own resolver
remembers (decision 0210). The platform domain must be one a public authority issues for, and one nobody has made on the
internet. `WEFT_ACME_ROOT` must not be set (so no `WEFT_E2E_ACME=1`): with it the router asks for any name, and the walk
proves nothing. The ACME directory `tools/e2e/router.sh` gives the router with `WEFT_E2E_HTTPS=1` is one nothing answers
at, so its log says each time it asked.

```sh
WEFT_E2E_HTTPS=1 WEFT_PLATFORM_DOMAIN=apps.example.com WEFT_PREVIEWS_DOMAIN=preview.apps.example.com \
  bash tools/factory/stack.sh up && . tools/e2e/env.sh
stamp() { tail -n0 -F "$1" | while IFS= read -r line; do echo "$(date -u +%T) $line"; done; }     # the logs hold no times
stamp $E/cp.log & stamp $E/router-a.log &
$W projects create site --repo acme/site; getent hosts <its name>       # nothing: this machine knows no such name
$W deploy site
$W servers diagnose srv_a
```

Within half a minute of "a name is published domain=site-<scope>.apps.example.com" in the control plane's log, the
router's says "the certificate authority is unavailable: client error (Connect); trying again in a minute" of that host,
and never "waiting for DNS to resolve". Diagnose says `refused` of it, with the same words.

Last run 24 December 2026: see row 207.

### 208. Servers installed, installed again and removed after Weft gave up its key

Weft forgets its SSH key to a server, and takes its line off it, once the server's agent has called in after the install
(decision 0251). The release is one of `tools/walk/releases.sh <tree> <out>`, which also builds the tree's programs; to have
the control plane check its signature, build that with `WEFT_RELEASE_PUBLIC_KEY=$(cat <out>/weft.pub)`. As root:

```sh
python3 -m http.server 4799 --bind 127.0.0.1 --directory <out>/www &
tools/e2e/down.sh --wipe; tools/e2e/repos.sh
WEFT_E2E_SRV_A=0 WEFT_RELEASES_URL=http://127.0.0.1:4799 WEFT_RELEASE_VERSION=0.2.0 tools/e2e/up.sh; . tools/e2e/env.sh
# The control plane stopped, and started again in $E with the environment it had (/proc/<pid>/environ) but for
# WEFT_AGENT_TOKEN: each agent then calls with its server's own key. The same, between an install and a turn, is the restart.
useradd -m -s /bin/bash wefttest          # their own public key in ~/.ssh/authorized_keys, and in /etc/sudoers.d/wefttest:
#   wefttest ALL=(ALL) NOPASSWD:ALL
#   Defaults:wefttest secure_path=<checkout>/tools/e2e:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
mkdir -p /run/sshd /run/systemd/system    # an sshd on 127.0.0.1:2223, by key alone; the install looks for the second
```

Where `/dev/net/tun` is root's alone (`ls -l`), start sshd under `unshare --mount --propagation private` with a node of mode
0666 bound over it, as `tools/walk/machine.sh` does. Without that the runtime service cannot start, and the agent waits 90 s
for it before its first call. Then, with `authorized_keys` read before and after each step:

```sh
$W servers connect 127.0.0.1 --port 2223 --user wefttest    # run the command it prints, which adds Weft's line
$W servers install <id>                                     # the line goes within about a minute; the user's own stays
$W projects create given --repo acme/site; $W deploy given --folder <a folder with an index.html>   # no key held: it serves
$W servers install <id>                                     # exit 6: "holds no SSH key ...: `weft servers rotate-key <id>`"
$W servers rotate-key <id>                                  # prints the command that adds the new key: run it, wait a turn
$W servers install <id>                                     # the key is still there, the install works, the key goes again
$W projects delete given; $W servers remove <id>            # "run `sudo weft-uninstall` on it": run it over ssh as wefttest
$W servers install-script <id> | ssh -p 2223 wefttest@127.0.0.1 sudo bash       # another server, by the script: it goes too
$W servers connect ... --keep-key; $W servers install <id>  # the line stays, and the list says "and keeps it"
$W servers install <id> --keep-key                          # the same for one connected without it
# the release's server stopped: install exits 7 and the line stays; started again, install works and the line goes
# sshd stopped right after an install: the list says "no SSH key", and `weft activity` names the line to remove
$W servers list; $W activity
```

Weft looks every 30 s, so a line that is to stay is looked for after 33 s or more. After each, the dashboard's Servers page
and the Team page's Activity tab, signed in as a member, at 1280 and 375 pixels. At the end `weft-uninstall`, then the user,
the sudoers file, the sshd and `/run/systemd/system` go.

Last run 24 December 2026: see row 208.
