# The walk

`tools/walk.sh` is the way to run the flows that a machine alone can run: it starts the stack from nothing, goes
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
not run there (`tools/walk/page.mjs`); its artifact `walk` has what every step said, the screens and the stack's logs. Below
that the page says what was answered otherwise than in the last walk of `main` before it (`tools/walk/otherwise.mjs`; whole in
the artifact's `otherwise.txt`): a report to read, which makes nothing red.

A step that wants something of the app waits for the app's own word of it (`until`): that something was sent, or that a
second has passed, says nothing of a busy machine. A fixed `sleep` stands only where a step looks that something does not
happen, or where the app's own clock is what is walked. An area there is none of in `WALK_ONLY`, or that no wave of `run.sh`
has, is refused (exit 2).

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
