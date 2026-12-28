# 0042: The dashboard, served by the control plane, signed in with the browser's session

Date: 2026-12-02. Status: accepted.

## Question

The PRD's dashboard is "Next.js with shadcn/ui for look and Vercel Labs UI SDK (@ui-sdk/core + React adapter)
for behaviors", pinned and wrapped in `web/ui`, built in `web/dashboard` from `web/ui` and `web/sdk` alone, and
operable by browser agents. Until now there was none: a customer drove everything with the CLI or MCP. Where
does it run, how does a browser prove who is asking, how does it stay one more client of the one contract,
and what makes it safe and easy for an agent in a browser to drive?

## Decision

- **Plain files, served by the control plane.** The dashboard is a Next.js app built as a static export
  (`output: "export"`): HTML, CSS and JavaScript, no Node server. The control plane serves them from
  `WEFT_DASHBOARD_DIR` at every path the API does not answer, at the API's own origin. Self-host stays one
  process, and the hosted control plane serves it the same way. Hashed assets (`/_next/static/`) are cached
  for a year; pages are revalidated on every visit, so a new release is seen at once. Without the setting,
  `/` says how to turn it on.
- **View state lives in the URL, in the query string**: `/project/?name=shop&tab=variables`. A static export cannot
  know project names in advance, and a query string can be bookmarked, shared and reloaded like a path.
- **The browser signs in with GitHub, and the API takes its session.** The session cookie the GitHub
  sign-in already sets (`weft_session`, `HttpOnly`, `SameSite=Lax`, decision 0013) is accepted by the API as
  a personal token is, but for what a session is refused ("what a session is given and refused", below): the member
  it names acts for the team they joined first, and removing them stops it on their next request. A request that
  changes anything (`POST`, `PUT`, `DELETE`) on the strength of the cookie must carry an `Origin` equal to the
  control plane's public URL (`WEFT_PUBLIC_URL`), or it is refused with `403`, so no other site can make a
  signed-in browser act (on top of `SameSite=Lax`, and because a browser
  always sends `Origin` on such a request). A bearer token, when sent, wins over the cookie and needs no
  `Origin`: scripts and the CLI are unchanged. A session that is over is refused with `401` (sign in again);
  one whose person is on no team with `403`, naming them and the `weft members add` that would let them in, so
  the dashboard can tell the two apart. Signing out (`POST /v1/auth/sign-out`) ends the session in the
  store and clears the cookie; like signing in, it is a browser page, not an API operation.
  _Changed 21 December 2026:_ the `Origin` check goes round every route the control plane has, its own pages' included,
  and no longer each on its own (`auth::hold_sessions_to_own_pages`), so a route added later has it too.
- **One more client of the contract.** The dashboard calls the API only through `web/sdk`, whose list of
  operations (id, method, path, inputs) is generated from `weft_contracts::OPERATIONS` and held to it by a test.
  So the dashboard cannot have an action the CLI and MCP lack: a new button starts as an operation in the
  contract, as every action does. Every write carries an idempotency key.
- **Look and behaviour.** `web/ui` wraps `@ui-sdk/react` and `@ui-sdk/core`, pinned to an exact version,
  styled with shadcn/ui's look in Tailwind. Nothing else imports them; `web/dashboard` writes no raw
  `<button>`, `<input>`, `<select>`, `<textarea>`, `<dialog>`, no `fetch` and no `/v1/` path. A static check
  holds both lines. _Changed 22 December 2026:_ a control in `web/ui` writes its own classes with `own:`, a Tailwind
  variant that gives them no weight, so what a page passes in `className` wins over what the control wears at
  rest. A state keeps its weight, so a page's background does not take a button's hover away: a page overrides
  a state's class under the same variant (`disabled:opacity-100`, `hover:no-underline`). Before, the order of the
  stylesheet chose between the two, and a page's class could lose without a word (#43, #53). The types refuse a
  control's class without `own:`. Merging the classes in the browser with `tailwind-merge` was the other way: the
  budget of JavaScript has no room for it.
- **Rules for browser agents** (PRD, "Dashboard rules for browser agents"): every control has a visible name or
  an `aria-label` (the types in `web/ui` require one where a control has no text); view state lives in the URL,
  which whoever sends a link writes: it is read in one place (`src/asked.ts`), which gives back a tab, a period
  or a name it knows, never words to draw (changed 21 December 2026: `/?deleted=…` drew any text as Weft's own
  notice, which now comes from the tab's own storage); nothing happens only on hover or only by dragging; a
  destructive dialog says exactly what goes and stays, and opens its button only once the resource's name is
  typed. Such a button carries `data-agent-confirm`, so the UI SDK's agent bridge leaves it to a person.
- **WebMCP: yes.** The PRD asked whether the dashboard's actions could be WebMCP tools. The UI SDK's agent
  bridge registers `snapshot`, `act` and `query` with `document.modelContext` in a browser that offers it
  (`registerTools`), and does nothing in one that does not. The dashboard registers them, with an `allow` that
  refuses any step on a control marked `data-agent-confirm`: an agent in the browser reads and changes what a
  person could, in one call instead of a dozen clicks, and the irreversible stays a person's. The refusal tells
  the agent, in the UI SDK's words, "Needs a person: … Ask them to do it themselves" (a bare `false` would read
  as "the person said no"), and the steps before it stay done, so the person finds the dialog open with the name
  typed. Changed 21 December 2026: five things are a person's, not two: giving someone or something access,
  choosing the code that runs, spending the team's money, removing something and changing production. The agent
  reads words on the page that anyone can write, a commit's message or a line of an app's log, and undoing one
  of the five does not take back what was done with it meanwhile; the API holds an agent's token back for the
  same reason (decision 0030). So beside what moved production or removed something, the buttons that add a
  member, make a bypass token or a share link, let someone into previews, mail the alerts or the
  encrypted variables, copy variables to another project, connect or install a server, a cloud account or a
  bucket, make a server, choose its size, raise an account's limit, set its autoscaling, hold an edge address,
  change a server's key, add a domain, save the build settings, the root directory or the production branch,
  make or import a project, and deploy the production branch carry the mark, each saying what it does. A secret
  shown once carries `data-agent-hidden`, which leaves it out of what the three tools say. An agent still fills
  each form in, for a person to press. It still deploys any other branch by itself, and still sets a variable,
  production's too: that is what it is for, it replaces a value it is never told, and the activity log says who
  set it. Every button that sends an operation that changes something is a person's unless
  `web/dashboard/src/browser-agent.test.ts` names it with why an agent may press it, so a new one is marked or
  decided as it is written. The bridge (`bridgeToBrowserAgent` in `web/ui`, 20 KB gzipped) loads only where
  `document.modelContext` exists; it hears controls made before it, so it comes after the first render. Its
  loader costs every page about a kilobyte.
- **Proved in a browser, against the real control plane.** The dashboard's promises are scenarios in
  `specs/features/dashboard/`, tagged `@browser` (which the Rust runner leaves to Playwright), run by
  Playwright through `playwright-bdd` against the real control plane binary (data in memory) and a GitHub
  stand-in. Every page is checked with axe at desktop and phone widths, and for sideways scroll. The control
  plane reaches the stand-in through `WEFT_GITHUB_URL` and `WEFT_GITHUB_API_URL`, settings that exist for
  GitHub Enterprise Server too.
- **Fast by construction**: no request is rendered on a server; a page is a file from the control plane's
  disk and one API call for what it shows; the JavaScript a first visit loads has a budget, held by a test
  (`tests/budget.mjs`, 175 KB gzipped: 175 at first, lowered to 172 once the activity log's words read routes, not every operation's summary, then to 165 once the deploy and new-project forms loaded when opened, which took 9 KB off each page, and raised back to 175 on 6 December 2026, at the maintainer's word, when the largest pages had grown to within 30 bytes of 165 and each small fix had to find its bytes elsewhere first). It counts what a browser with JavaScript modules fetches, which is every
  browser the dashboard serves: Next's `noModule` polyfills (39 KB) are fetched only by older ones, and counting
  them had made the budget look full at 210 KB when a page took 172.
  A project's tabs past the first load their code when opened (`later` in `src/later.tsx`), so a tab's controls
  (the confirm dialog, say: 28 KB gzipped) cost nothing on a page that does not show them. Not `next/dynamic`:
  it suspends even for code already loaded, and React keeps a fallback on screen for 300 ms once shown, so a tab
  whose code was there still took 350 ms to draw; `later` draws code it has at once. `@weft/ui` declares
  `sideEffects: false`, without which every page took every control from its barrel. The SDK's client reads
  `ROUTES` (each operation's method, path and input names), generated beside `OPERATIONS` (every summary
  too), so a page carries what a request needs and no operation's description. It reads only what a browser's
  session may be allowed: what the operator's token alone may do (taking a project down, halting the agent
  rollout) or no session may ask for (below) is never sent from a page, so its routes are `OPERATOR_ROUTES`
  and `TOKEN_ROUTES`, in a generated module of their own that only the activity log reads, since a bundler keeps a
  module's used exports together wherever they are used.
  The build writes a Brotli and a gzip copy beside each text file (`scripts/compress.mjs`, at the strongest
  settings), and the control plane sends the copy a browser takes, saying so in `Content-Encoding` and `Vary`:
  compressing once at build time costs no CPU as pages are served. Every file carries an `ETag` (its size and
  when it was written, per copy), so a page revalidated on a visit is a `304` of no body. Measured on the e2e
  stack, a first visit went from 573 KB on the wire to 157 KB: 714 ms to 336 ms to its load event on a 9 Mbps
  link with 60 ms round trips, 3.3 s to 1.2 s on 1.6 Mbps with 150 ms; a visit after that is about 1 KB.
  **At production's distance**, before epic #398 (b5f901f0) and after it (8b758403), on 25 December 2026: two teams of 15
  projects on 5 servers each, whose agents call in, and a database 70 ms a trip away.

  | | Before | After | Aim |
  | --- | --- | --- | --- |
  | `projects.list` | 3.8 s | 330–370 ms | 400 ms |
  | `servers.list` | 2.4–2.6 s | 240–400 ms | 400 ms |
  | a project, its deployments | 2.3–2.8 s | 150–170 ms | 500 ms |
  | `metrics.full` | 11.9 s | 10.7 s; 150–210 ms since #1047 | 500 ms |
  | `app_key.get`, `marketplace.list` | 0.9–1.3 s | 430–720 ms; 150–300 ms since #1048 | 500 ms |
  | `clouds.list`, `bypass.list` | 580–720 ms | 430–720 ms, half of it waiting for a connection (#1069) | 500 ms |
  | every other call a page makes as it opens | up to 7.6 s | 70–500 ms | 500 ms |
  | the projects opened, seen before | 3.9 s | 120 ms | |
  | a project from the list, never seen, then seen | 3.4, 3.2 s | 490, 70 ms | 500 ms, never seen |
  | its variables tab, never seen, then seen | 870, 770 ms | 630, 65 ms (#1069) | 500 ms, never seen |
  | the servers after a reload, from the end of the HTML | 2.6 s | 64–73 ms, less since (below) | 80 ms |
  | the servers in a new tab, from the end of the HTML | 2.5–2.8 s | 104–117 ms, less since (below) | 120 ms |

  The pages are timed over 9 Mbps with 60 ms round trips, each step to its data on screen.
  **With 50 projects and 50 servers a team** the two lists ask the database for as long as with 15 and 5 (140–220 ms), and
  the rest is the wait for one of the ten connections of decision 0244 while a hundred servers call in. On 25 December 2026
  that was 5.0–5.2 s, and agents' calls were refused. On 27 December (8415291a, #1069) none was, every server read online
  (the second team's in a run of their own), and each list was asked for every three seconds, for three minutes (130 s in
  the first row):

  | A hundred servers call in | `projects.list`, middle and highest | `servers.list` | Over 400 ms |
  | --- | --- | --- | --- |
  | nothing waits, the agents' release has gone out | 147, 204 ms | 146, 216 ms | 0 of 86 |
  | a build waits in each team, a release goes out in stages (two runs) | 183–195, 403–817 ms | 211–216, 431–864 ms | 20 of 238 (#1412) |
  | the same, just after a control plane started: all call in at once | 461 ms, 3.7 s | 501 ms, 3.6 s | 59 of 110 (#1411) |
  | the same on another machine, as it was | 444 ms, 3.4 s | 372 ms, 3.0 s | 52 of 108 |
  | there, with claims that end at moments of their own (#1411, two runs) | 221–287 ms, 4.1–4.4 s | 247–341 ms, 3.9–4.1 s | 65 of 198 |
  | a third machine: a build waits, a release goes out in stages | 192, 479 ms | 196, 584 ms | 8 of 120 |
  | there, with a share of the connections for claims (#1412) | 151, 199 ms | 150, 239 ms | 0 of 118 |

  The two rows of #1411 are one stack on 27 December, the control plane alone changed, and so are the last two. As it was, deliveries claims came in 10
  of the 20 seconds of a turn, in the third minute too; now claims of both kinds come in all 20 from the second minute on
  (decision 0043), and are as many: 300 a minute of each. After the first minute 37 calls were over 400 ms before, and 22
  and 9 in the two runs since. In the first minute nothing is won, 15 before and 16 and 18 since: every server still asks
  again within five seconds of the start, and those are the calls that took seconds.
  Nine of the ten connections answer. An idle server's turn, every 20 seconds, holds one for 14 trips, so a
  hundred keep five busy, and no page waits. While a build waits that none of the team's servers takes, and a release goes
  out in stages, it is 20 trips, or 22 where the control plane bills: 7.6 were busy, and all nine for half of the time, on
  a stack that did not bill. By that count about seventy servers keep five busy then, or sixty-five where it bills. A
  Variables tab never seen takes 330–520 ms in the first row and 420–590 in the second. Since #1412 claims have four of the
  ten at most, and an idle server's turn is 10 trips, or 13 in that second case: the tab takes 398 ms in the middle, and
  what waits is the claims (decision 1412 has how long). To measure it again:
  `docs/e2e/210-*`.
  **A page seen before** was meant to have its data on screen 50 ms after its HTML, and does not always. Profiled on 25
  December 2026 (#1049), on a slower machine than the table's, of four processors, and timed 24 times in turn with the
  build before it: a reload went from 68–75 ms to 54–56 in the middle, a new tab from 154–162 to 92–94. `flow-timing.mjs`,
  three times over, gave 53–79 ms and 80–116. What went was ours: scripts compiled a function at a time as the page was
  drawn (`scripts/hint.mjs` has Chrome compile them whole beside the page: 30 ms of a new tab, and a first visit ever went
  from 365 to 325 ms; a script it changes gets a name of its own, as a browser keeps one for a year under its name and
  would never see the hint), the first use of `Intl` in a new tab (10 ms: `src/when.ts` writes by hand what a page draws
  first), and reads and later code sent for between drawing and painting (10 ms: `src/painted.ts`). What is left of a new tab after
  its scripts came is the browser starting a process and React in it: the first layout, held up by the compiling beside it
  (10–14 ms; hinting fewer scripts shortens it, and costs 20 ms more than it saves), taking in the three largest scripts
  (10 ms), starting Next and React (7 ms), taking up the page's file (5 ms), and drawing the page (18–25 ms, 3–5 of them our
  components). A reload has the last three: 4–7, 5 and 13–18 ms. So what is held is 80 ms after a reload and 120 ms in a new
  tab, on such a machine; less takes less JavaScript, or another way to start it than Next's.
- **Moving around never loads the page again.** A click on a link to one of the dashboard's pages goes to Next's
  router (`src/navigation.tsx`), and a link that changes only the query (another tab) to the browser's own
  `history.pushState`, which the router follows with nothing to fetch. Links stay plain `<a href>`, so a link
  opened in a new tab or window is the browser's as ever, and `next/link` adds nothing to the budget. Pointing at
  or focusing a link starts the reads its page makes (`src/preload.ts`), and once the browser is idle the code
  of every page and of the open page's tabs is fetched, so a page opened for the first time waits only for its
  answers. A page's own reads go out beside the sign-in check, not after it.
- **A page seen before shows what it showed, then catches up.** Answers are kept while the dashboard is open
  (`src/use-operation.ts`): a page draws its last answer at once and reads again behind it. Those that fill the pages
  opened most are also kept between visits, in the browser's storage, for as long as the person stays signed in: a page
  reloaded or opened in a new tab draws them right after its first draw, before the browser paints and before the API has
  answered (`src/kept.ts`; which ones, for whom, and when they go is decision 0263). A page that opens shares a
  read still on its way (its preload's), and a part of it that is drawn later takes the answer already in and asks
  nothing, when all three hold: it was asked for since the page was opened (its address loaded, a link to it clicked,
  the browser's back or forward button) or at most a second before; it came at most ten seconds ago; and no change was
  sent from this tab, or on its way, since it was asked for. Next's router itself says that a page opens
  (`instrumentation-client.ts`), before it draws any of it: a listener of ours beside its own runs after the part has
  read. So each read goes out once, whichever answer comes first, and what a page ends on is never older than a second
  before it was opened. In every other case the part reads afresh, as does every read after its first: one repeated,
  and `reload()` after a change. An answer taken so keeps the time it came, and an older read answering late never
  replaces a newer one's answer. The first lines of a project's logs, which only that tab reads, are cut short as the
  tab is left and given up after a minute, so a read that never ends keeps nobody who comes back from the lines. What
  a page reads is started by `src/preload.ts`; the reads that can only start later are listed, each with what it waits
  for, in `tests/steps/page-reads.ts`, whose scenarios fail on any other. What it comes to is below, at production's distance.
- **A page that repeats a read asks once at a time, and never shows an old answer as live.** The wait before the next
  read starts when one ends (`useOperation`'s `everyMs`), so an answer slower than the wait is shown and a slow control
  plane is not asked for more. After ten seconds without an answer the page says what is slow, and when a repeated read
  is late or fails the last answer stays, under a line with the time it came (`src/old-answer.tsx`). It holds for the
  Servers page and a project's metrics, whose rounds also give each server's router a minute (decision 0099). A repeated
  read that has not ended after a minute is given up as failed, and the next one follows: a connection gone dead never
  ends by itself. A reason that several reads of a page share is said once, over the first; those below it add only the
  time they were read, where it is another minute.
- **Logs follow by asking again.** The Logs tab reads the newest lines (`logs.get` with no `after`), then, while
  following, what came after the last line it has (`after=next`), every two seconds: the API's paging, no stream
  or socket of its own. Pausing stops asking; resuming asks from where it stopped, so nothing is skipped.
- **Metrics read again every 20 seconds** (`metrics.get` for the period in the address), the agent's own pace
  of sending minutes (decision 0054); a period's read is in the page's preload like any tab's, and the code
  that draws it loads with the tab.
- **Removing something asks for its name to be typed** (`Confirm` in `web/ui`), and its button carries
  `data-agent-confirm`, so a browser agent leaves it to a person. A value typed in (a variable's) is marked
  `data-agent-secret`. Listings never carry values (as `weft env list`); Edit and Copy from project stay
  name-only; Export encrypted `.env` emails ciphertext and shows the one-time key once (decision 0200).

- **What the API writes between backticks is code on the page** (`Words` in `web/ui`): its messages name
  commands and values that way (`weft members add monalisa`, `9LIVES`), and every `Notice` reads them so.
- **A team's servers have a page of their own** (`/servers/`), since they belong to the team, not to a project:
  connect one over SSH, add the key Weft made for it (shown again on its row until it is installed, from
  `servers.list`'s `add_key`), install over SSH or copy the command that installs it over one's own SSH
  (`install_command`, shown when asked for; it holds no key), and set what each takes. The list reads itself again
  every five seconds, so a server just installed comes online without a reload; its forms load after the list
  (`later`), as tabs do.
- **A team has a page of its own** (`/team/`): its members (add by GitHub login, once GitHub confirms who adds them; remove
  after typing it), its
  tokens (the command that makes an agent's, for one project and some days, since a session is refused making one;
  any revoked after typing its id) and the activity log, each a tab that loads when opened. A team is one customer
  with its own servers (decision 0041), so nothing on it reaches another team.
- **A secret Weft makes is shown once** (a bypass token, a share link): in a `Command` with a Copy button, in
  the CLI's words, and never again; after a reload the page lists only what `bypass.list` lists, ids and scopes.
- **A team's cloud accounts are on its Servers page**, under the servers they make: connect one (its API token in
  a field marked secret, never shown again), set the autoscaler to on, a dry run or off (saved as it is chosen),
  make a server in it, and destroy a server or disconnect the account after typing its name. Servers made there are
  listed with the rest, marked with the account they were made in.
- **The team's bucket is on the Servers page too**, under Storage, because it is where those servers keep their
  builds (decision 0046). Its line says where builds are kept now; "Connect a bucket" opens the form (the secret in a
  field marked secret), with the key's least-privilege policy beside it, written by the API for the bucket and prefix
  as they are typed (`storage.policy`). A connected bucket shows the place, endpoint, region and key id, and is
  disconnected after typing its name. Its button is quiet, so the page's own action, Add a server, stays the one
  that stands out.
- **A project comes over from Vercel on the Projects page**, below New project: the Vercel project, a token in a
  field marked secret (used for the import and never kept), its team if it has one, and the Weft project to make or
  add to. The page says what was made and lists what was not carried over in the API's words, each with what to do
  instead. The API's messages name no CLI flag, since every surface shows them.

## Consequences

- The dashboard's gate builds the control plane, so it runs when the dashboard, `web/ui`, `web/sdk`, its
  scenarios, the contract, the control plane's HTTP layer or the GitHub, Hetzner or Vercel stand-in changes, and not otherwise
  (`xtask/src/affected.rs`). The rest of the control plane is the Rust gates' to check.
- A self-hosted control plane ships the dashboard's files beside its binary (the release's `dashboard/`
  folder) and points `WEFT_DASHBOARD_DIR` at them.
- Responses are typed in `web/sdk` by hand for what the dashboard reads; the features, which run against the
  real control plane, are what catch a type that drifts. Generating them from the Rust types is for when the
  contract carries its responses' shapes.

## Changed 21 December 2026: a browser's session is not given the variables' values

"Listings never carry values" was true of the page and not of the session behind it: the cookie that signs the
dashboard in also answered `env.pull`, whose route the dashboard's own code carried, so a script running on the page, or
whoever sat at a browser left signed in, could read every value of every project. The contract now lists the operations
that hand out a secret Weft keeps and whether a session is given each (`weft_contracts::secrets`):

- `env.pull` is refused to a session (`403`), which says to run `weft env pull`. A person's own token, the operator's
  and an agent's in its scope read them as before.
- `servers.install_script` was given, for the Servers page to show. It is refused since 22 December (below).
- `env.export` is given: its key opens only the file mailed to an address confirmed for 12 hours or longer, which no
  answer carries (decision 0200).

The activity log writes down each operation on that list (decision 0190), and the TypeScript SDK's `call` does not take
one a session is refused, so a page that asks for it does not compile. A test reads the schema of every answer for a
field that reads like a secret, and fails until the operation is listed, or said to hand out none.

## Changed 22 December 2026: a browser's session makes no token and runs no command

Refusing `env.pull` left two ways around it. A session could make a token, which goes on working for days after its
browser is signed out, and could run a command, which reads the variables it runs with. So a script on the page, or
whoever sat at a browser left signed in, could still take away more than the session. The contract now also lists the
changes no session may ask for (`NO_SESSION` in `weft_contracts::secrets`):

- `tokens.create` is refused to a session (`403`), for every reach, and says to run `weft tokens create`.
- `runs.create` is refused to a session (`403`), with or without a deployment, and says to run `weft run`.
- A request refused so takes no part in idempotency keys (decision 0031): a member's keys are shared by their token and
  their browser, and the answer kept under one may hold a token.

A person's own token, the operator's and an agent's do what they could. Both stay changes to the activity log, which
marks a refused one as refused, and the SDK's `call` takes neither. A test fails for any operation that answers a token
for the API and is not refused to a session.

The Team page's "New token" writes the `weft tokens create` to run where the person ran `weft login`, and the token is
shown there. The page is not told when one is made, so its list reads itself again, five seconds after each answer: timed
from the answer and not from the question, or a list slower than that would be dropped for the next and never shown.

## Changed 22 December 2026: a browser's session is not given a server's install script

A server's install script holds the key that enrols the server. A script on the page, or whoever sat at a browser left
signed in, could read it and enrol a machine of its own as that server, one the team's builds and variables are sent to.

- `servers.install_script` is refused to a session (`403`), before the server is installed and after, and says to run
  `weft servers install-script`. It stays on the list of what hands out a secret, so the activity log says who was given
  a script, and who was refused one (decision 0190). A person's own token and the operator's are given it as before, and
  an agent's token is refused it as before.
- The server's row shows the command to run instead: `weft servers install-script <id> | ssh root@<host> bash`, or with
  `sudo -n bash` for another user, and `ssh -p` for another port. The API gives it whole as `install_command`, for as
  long as it gives `add_key`, because the server's address in the list has no port. It holds no key: the CLI fetches the
  script with the token `weft login` left where the command is run.

What this keeps from a session is reading the key. A session may still connect a server and have Weft install it over
SSH, as a member does from the page.

## Changed 23 December 2026: a member is added once GitHub confirms who adds them

Whoever is added to a team sees and changes everything it has, for as long as they are on it. A session could add anyone,
so a script on the page, or whoever sat at a browser left signed in, could let themselves in and stay.

- `members.add` is refused to a session (`403`, on `NO_SESSION`) and says to run `weft members add`. A person's own token
  and the operator's add members as before, by the API, the CLI and MCP.
- The Team page's form goes to a page of the control plane (`/v1/auth/members`), and on to GitHub with its account picker,
  as `weft login` does (decision 0013, "`weft login` is confirmed at GitHub"; the same code, `asked_at_github.rs`). What is
  sealed is whom to add, who asked and for which team. A login that cannot exist is refused before that.
- **When GitHub names the account that asked**, that login is added, or asked onto the team where anyone may sign up
  (decision 0219). It happens as the browser comes back, not on the page it ends on, so loading that page again adds nobody.
  The page says what came of it in the CLI's words, with the link to say yes at, and leads back to the team.
- **Somebody else, a return after ten minutes or a second one, anything changed on the way, and a person who left the team
  meanwhile** add nobody, and the page says why.
- The activity log has it as it has `members.add`, under who asked.

The order, and what goes wrong without each part of it, is `specs/tla/AskedAtGitHub.tla`, where this is one of the kinds of
request. `add_member_tests.rs` tries its broken versions on this request. What decision 0013 leaves open is open here too.
Removing a member stays a session's to do: it lets nobody in.

`browser-agent.test.ts` finds what a page sends by its operation, and a form names none, so it now also holds every form
that goes to a page of the control plane to `data-agent-confirm`, or to a reason why an agent may send it.

## Changed 23 December 2026: what a session is given and refused, in one place

The rule is decision 0200's: a session is given no token that acts on the API, no key a server calls in with, and no
variable's value. A token that acts on the API is one that changes something or reads a variable's value.

**Refused** (`403`, with the command to run instead, in the activity log as refused; `weft_contracts::secrets`):

| Operation                | Why                                                                               | Instead                                         |
| ------------------------ | --------------------------------------------------------------------------------- | ----------------------------------------------- |
| `env.pull`               | It answers the variables' values                                                  | `weft env pull`                                 |
| `tokens.create`          | The token goes on working once the browser is closed                              | `weft tokens create`                            |
| `runs.create`            | A command reads the variables it runs with                                        | `weft run`                                      |
| `servers.install_script` | It holds the key that enrols a server                                             | `weft servers install-script`                   |
| `members.add`            | Whoever is added sees and changes all the team has, for as long as they are on it | `weft members add`, or the Team page, by GitHub |

What the operator's token alone may do is refused to a session as it is to every member.

**Given, though it reads like a secret**:

- The key of an encrypted export (`env.export`). It opens only the file, and the file is mailed to an address confirmed
  for 12 hours or longer, so no session holds both (decision 0200).
- What a request itself makes and is shown once: a bypass token, a share link, a webhook's signing secret. The first two
  open an app to a visitor and the third signs what Weft sends. None acts on the API.

**Needs a yes at GitHub**, which must name the account that asked (decision 0013): `weft login`, everything a person can do
for an MCP client (decision 0161), and adding a member. Each lets something or somebody in for longer than the session.

**One click, with no yes at GitHub**: letting an MCP client in to read. Its token reads what decision 0241 lists for up to
90 days, and is refused `env.pull` and every change.

What a session may do that reaches the variables by another way, and why that is accepted, is in decision 0200.

`callers_session_tests.rs` holds all of this in one go. It signs a browser in, sets a variable, and asks for every
operation in the contract and every page of the control plane that takes a change, as the router lists them. No answer may
hold the value, a token the API takes or a key a server calls in with. An operation added later is asked by its row in
`callers.txt`, which it must have, and a page added later fails the test until it is asked too.
