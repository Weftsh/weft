# Changelog

What changed in each release of Weft Deploy, for the people who use it. The newest release is first. A release writes
its own section, and no other change writes here: [decision 0110](docs/decisions/0110-changelog-roadmap-cla-openapi.md).

## Unreleased

## 0.1.42 (2026-12-30)

### Command line

- `weft run` on an app whose settings its server cannot read says which file and why. Before, the command ran in the
  wrong folder and without the app's image (#2451).
- The build log of a skipped deployment says that nothing was built, and why, where it used to be empty. The dashboard
  shows the same (#2527).

### Servers

- On a server whose disk is nearly full, an app that wrote nothing is no longer stopped because its server failed for a
  moment to read the app's folder or its output (#2416).
- While a minute of an app's access log cannot be read, the agent says so in the server's journal once a minute, not once
  a second (#2521).

### Self-hosting

- A control plane can have a demo. Started with `WEFT_DEMO=1`, it lets anyone look around the dashboard from the sign-in
  page without an account, with "Continue with GitHub" on every page. What they see is made up: three projects with their
  deployments and build logs, one of a build that failed and one of a build under way. The demo reads no team's data and
  nobody can change it. Without the setting there is none (#2456, #2469, #2471).
- An operator can set the email and the password's digest a reviewer will sign in to the demo with
  (`WEFT_DEMO_REVIEWER_EMAIL`, `WEFT_DEMO_REVIEWER_DIGEST`), and make that digest with
  `weft-control-plane digest-password`. No page asks for them yet (#2480).

### Marketplace

No service can be installed yet. This is ready for when one can:

- Deleting a service backs it up one last time first, and deletes nothing if that backup fails. For a service that cannot
  be backed up, tick the box in the dashboard, which says what is lost before you do, or use
  `weft marketplace delete <service> --without-backup` (#2459, #2468, #2470).

## 0.1.41 (2026-12-30)

### Command line

- The `weft` command works behind a proxy that shows its own certificate, once `SSL_CERT_FILE` in your shell names that
  proxy's authority (#2352).

### Servers

A file on a server that is there and cannot be read, as when its disk fails for a moment, no longer counts as one that
was never written:

- An agent that cannot read what it wrote down about its apps keeps them running as they are and says which file to
  mend. Before, it started frozen apps, sent output twice or took running apps out of service (#2426).
- A cron job is not called twice in the same minute (#2394).
- A new release of the agent that will not start is taken back also when the note that it is on trial cannot be read
  (#2394).
- A request your app's routes send on no longer goes out without the variables they add. The visitor is asked to try
  again, and the next request is answered in full (#2417).
- A frozen app whose snapshot cannot be read says in its log why it started afresh (#2422).
- Who came to an app stays in its log when a minute of it cannot be read at first (#2421).

### Self-hosting

- A control plane behind a proxy with a certificate of its own reaches the services it uses, once `SSL_CERT_FILE` names
  the proxy's authority: it publishes names at Cloudflare, Route 53 or DigitalOcean, makes servers in teams' cloud
  accounts, bills through Stripe, imports projects from Vercel, checks apps' addresses with Web Risk and sends analytics
  and its log lines to PostHog. One that has the variable set already goes by that file for these too from now on
  (#2423, #2444).

### Marketplace

No service can be installed yet. These are ready for when one can:

- The dashboard installs a service: give it a name and a server, and its card says how far it is, or why it failed
  (#2429).
- `weft marketplace backup-config <service> --own-bucket`, or "Use the team's bucket" on the service's card, backs a
  service up to the bucket your team has connected, with no key to give again. The service says when it is backed up,
  and that nothing is backed up once your team's bucket has changed (#2384).

### Known

- While a minute of an app's access log cannot be read, the agent says so in the server's own journal about once a second,
  not once. Nothing is lost by it: https://github.com/Weftsh/weft/issues/2442.

## 0.1.40 (2026-12-30)

### Servers

- A server behind a proxy that shows its own certificate can use its team's bucket, for uploaded folders, builds, caches
  and backups, once `SSL_CERT_FILE` in `/etc/weft/agent.env` names that proxy's authority (#2343).

### Dashboard

- What you have to do by hand is easier to follow. When you drain, remove or destroy a server, or turn edge mode off, each
  DNS record to change has a line of its own, and so have the uninstall command and what to do about the bucket's key
  (#2335).
- The same goes for the DNS records left after you delete a project, servers whose builds failed for different reasons,
  servers that have yet to build a deployment, servers with an older agent, and what was not deployed again after you
  changed a variable, a key or a linked service (#2349, #2390).

### Marketplace

No service can be installed yet. These are ready for when one can:

- `weft marketplace show` says why a service is stopped, still starting or failed (#2345).
- `weft servers drain`, a refused `weft servers remove` and the dashboard also say to link a service to its apps again
  once it is restored on another server (#2335).

## 0.1.39 (2026-12-30)

### Servers

- **Shut out whoever guesses SSH passwords.** Five failed SSH sign-ins from one address within ten minutes shut it out of
  SSH, and of nothing else, for ten minutes. An address somebody signed in from in the last seven days is never shut out.
  On a server Weft made this is on by itself. On a server you connected, run `sudo weft-ssh-guard on`; `off` ends it and
  every block, and `status` says which it is and how many addresses are shut out. The command comes to your servers with
  this release, with nothing to install. Where sshd is set to `UseDNS yes` it cannot count every wrong password, and the
  log of the server's runtime service then says so and how to change that (#2222, #2274, #2325, #2336).
- Removing Weft from a server, or running `sudo weft-uninstall` on it, takes away what later releases added there too,
  however long ago the server was connected (#2305).
- A server behind a proxy that shows its own certificate for every address comes online once `SSL_CERT_FILE` in
  `/etc/weft/agent.env` names that proxy's authority (#2220).
- Making or removing a server in your cloud account no longer fails with "Connection reset by peer" because the provider
  was just closing an idle connection (#2238).

### Deploys and connections

- An app no longer fails to start, nor a Dockerfile's build, because something changed on the server's local network at
  the moment its own network was made (#2293).
- A build, a deploy, a backup or a cache no longer fails with "Connection reset by peer" because your bucket, or a place
  build tools are downloaded from, was just closing an idle connection (#2278).
- The same holds for signing in with GitHub, paying for the plan, comments on pull requests, DNS records and imports from
  Vercel (#2250), and for webhooks, uptime checks, remote images and certificate orders (#2254).
- For those who host Weft themselves: a control plane behind a proxy with a certificate of its own signs people in with
  GitHub, uses its GitHub App and comments on pull requests once `SSL_CERT_FILE` names the proxy's authority. One that
  has the variable set already goes by that file for GitHub too from now on (#2279).

### Marketplace

No service can be installed yet. These are ready for when one can:

- `weft marketplace list` and `weft marketplace show` name the server a service runs on and, while that server is offline,
  say since when nothing is known of the service (#2286).
- `weft servers remove` and `weft servers destroy` leave a server with a service on it alone, and say which service it is
  and how to take its data to another server (#2287).
- `weft servers drain` and the dashboard say which services stay on the server, and how to have one on another server
  (#2309).
- The autoscaler never takes away a server with a service on it, and goes on scaling in the others (#2317).
- `weft marketplace delete` leaves a service that cannot be backed up alone and says what would be lost.
  `--without-backup` deletes it all the same (#2272).

## 0.1.38 (2026-12-29)

### Servers

- **Turn SSH passwords off with one command.** Run `sudo weft-ssh-keys-only on` on a server you connected, and its SSH
  takes keys alone. It refuses while that could lock you out: root or a user in the group `sudo` has to have signed in
  within the last seven days with a key that still works and is not Weft's. `off` turns passwords on again, and `status`
  says which it is. The command comes to your servers with this release, with nothing to install (#2148).
- Memory that Marketplace services hold will count as set aside in `weft servers diagnose`, the servers list and the
  autoscaler's reasons, so an app is not sent to a server that only looks free. No service can be installed yet
  (#2205).

### Website and dashboard

- Before you sign in at app.weft.sh, the page says that signing in is agreeing to the terms, and links them (#2174).
- The Marketplace on weft.sh takes from Weft's own catalog which apps can be installed, so its list and each app's page
  always say the same. None can be installed yet (#2177). Self-Hosted Neon's page will also say which servers take no
  service: those that run apps as plain processes or under gVisor (#2192).

## 0.1.37 (2026-12-29)

### Servers

- **See how full a server's disk is.** `weft servers diagnose` says it. While there is still time to make room, by
  default from 80% of the disk's space or 90% of its inodes, the server is said to need attention: in
  `weft servers list`, on the Servers page and by the `server.hygiene_alert` webhook. A server says it from this release
  on (#2099).
- Installing Weft on a server again names the settings of yours that it left out of `agent.env` and `router.env`, and
  says how to add them back (#2111).
- `weft servers diagnose` can say whether Weft blocks SSH guessing on a server, and how many addresses were blocked when
  the server last reported. A server whose SSH takes passwords is then also told when Weft does not block guessing. No
  server reports this yet, so nothing changes for you until a later release (#2157, #2170).

### AI agents

- **ChatGPT can read your Weft.** Add `https://mcp.weft.sh/v1/mcp` in ChatGPT as a connector and sign in: it reads your
  projects, deployments, logs and metrics. It can never change anything, whoever lets it in (#2162).
- An MCP client such as Claude shows each of Weft's tools by a readable title, "Pull environment variables", in place of
  a name like `pull_env` (#2127).
- An agent asked to set up Weft's starter says that its repository is not public yet and uses one of your own, instead
  of telling you to fork what you cannot open (#2140).

### Website and docs

- [weft.sh/docs/quick-start](https://weft.sh/docs/quick-start) takes you from nothing to your first app live, and
  weft.sh/docs leads there first (#2114). What it says of Weft's starter is checked, so it cannot go on saying that the
  starter is not public once it is (#2131).
- [weft.sh/terms](https://weft.sh/terms) says what you agree to when you use the hosted Weft, and
  [weft.sh/support](https://weft.sh/support) where to get help (#2153).
- [weft.sh/server-hygiene](https://weft.sh/server-hygiene) names all eight things Weft checks on a server, how full its
  disk is among them (#2133).

## 0.1.36 (2026-12-29)

### Docs

- **A quick start.** [One page](https://github.com/Weftsh/weft/blob/main/docs/quick-start.md) takes you from nothing to
  your first app live, step by step, on the hosted Weft or on a server of your own. It also says which DNS records to
  make before your apps move to a domain of your own, so they stay reachable (#2088).
- The agent skill says that production is the project's production branch, and where to read which one that is. Where
  that branch is not `main`, a coding agent no longer takes a deploy to it for a preview (#2049).

### Weft's own checks

- That a project's Settings tab says who rotated production's key is checked as before, now also when the page is slow to
  show it (#2022).

## 0.1.35 (2026-12-29)

### Apps

- **Stop and start an app on the dashboard.** "Stop project" on a project's Settings tab stops it, and "Start" there, or
  in the notice on each of its tabs, brings it back. The list of projects says who stopped it and since when (#2010).
- **See which app went over its memory.** The Deployments tab and `weft deployments list` say when an app last went over
  its memory, how often in the last 24 hours, and how to give it more: the tab links to the setting, the list names the
  command. Its server needs 0.1.34 or newer (#1979, #1996).
- A deploy that waits for more memory than any of your servers has free says so at once, and what helps, also while an
  app is being moved (#2012).
- What `weft app-key` and `weft import vercel` tell you to run to deploy production again keeps the app it serves, also
  one deployed from a folder or promoted from a preview (#2009).

### Servers

- **Releases behind a proxy with its own certificate.** A server behind a proxy that shows a certificate of its own for
  downloads takes new releases once `SSL_CERT_FILE` in `/etc/weft/agent.env` names that proxy's authority, from this
  release on. Installing Weft on the server again keeps that line. The proxy must leave the control plane's certificate
  as it is (#1994).

## 0.1.34 (2026-12-29)

### Apps

- **Stop an app without deleting anything**: `weft projects stop shop` ends its web processes, workers, crons and
  background jobs, and `weft projects start shop` brings it back with the same variables, domains and deployments. In
  the API and MCP too. Visitors read that the app is stopped, and a push does not start it. `weft projects get shop`
  says "stopped" once every server has said that nothing of it runs, so you can move a worker to or from another host
  without it running twice. A server says so from this release on (#1983).
- `weft deployments list --json`, the API and MCP say when an app last went over its memory, the limit it had then, and
  how often in the last 24 hours, once its server has this release (#1970, #1982).
- `weft deployments list --json`, the API and MCP also say which deployments run with production's memory setting, as
  `runs_as_production`. That includes the newest build after a rollback. The others have the previews' setting (#1990).
- The log line of an app that went over its memory says how to give it more (#1968).
- After `weft rollback`, the build that production left keeps production's CPU and process limits when it starts again.
  It got a preview's before (#1980).

### Servers

- The activity log always says when Weft added a cloud server by itself, and what became of one whose provider never
  answered when Weft asked for it, also when something failed right after (#1953, #1978).
- When autoscaling holds at your cloud account's limit, the activity log and the mail name one limit, the account's own,
  also when you have servers of your own (#1958).

## 0.1.33 (2026-12-29)

### Apps

- **A deploy right after another starts at once.** A server no longer finishes reporting on the last deploy before it
  takes the next one (#1902).
- **Background jobs wait for an app that is not live.** Jobs queued for an app that has nothing live yet keep all their
  attempts, are delivered once it is live, and hold up no other app's jobs. A job that comes due while its app is taken
  down also keeps its attempts, and is delivered once the app is put back (#1909).

### Servers

- The activity log always says when and why Weft begins to move an app to another server, with the DNS record to change
  where there is one, and when and why it begins to serve a busy app from a second server or takes it back, also when
  something fails at that moment (#1921, #1939).

### Website

- <https://weft.sh/server-hygiene> shows what `weft servers list` prints today, with how much memory is free and the
  size each app is counted with (#1917).

### Known

- When autoscaling holds at your cloud account's limit and you also have servers of your own, the activity log and the
  mail name two different limits. The first, in the headline, is the account's own:
  <https://github.com/Weftsh/weft/issues/1857>.

## 0.1.32 (2026-12-28)

### Apps

- **Say how much memory an app gets**, from 128 MB up, for production and for previews: `weft projects update shop
  --memory-production 128 --memory-previews 128`, the API or MCP. A tiny app leaves room for others on its server, and
  a large one gets what it needs: where its server has no room, it moves to one that has, or with autoscaling on, to a
  new one. The amount holds from the next deploy, `default` goes back, and an amount no server of yours could hold is
  refused as you set it. The project's Settings tab in the dashboard shows both amounts and changes them too
  (#1878, #1891).
- `weft projects get` shows the memory an app has and what its next deploy gets. It names a server that still serves
  your production with 512 MB because its agent is from before memory settings, also where production is only spread
  to it (#1878, #1888).
- An app whose deploy waits for more memory is not moved by the autoscaler meanwhile, so the deploy never goes live
  with less than you set. `weft clouds list` and the activity log say why the app stays (#1884).
- **A rollback or a promotion made while another app on the server is still starting no longer leaves visitors
  waiting**: the version that answers is served until the server can start the other. A server also hears of such a
  change within about two seconds, whatever its apps are doing (#1825).
- Background jobs of your team's other apps are delivered as before while the record or the key of one app cannot be
  read, as while Weft is being updated. That app's own jobs wait, and those whose record cannot be read lose no
  attempt (#1851, #1875).
- From a minute after Weft was updated or restarted, the first deploys no longer wait for the database to learn what
  they ask (#1874).

### Servers

- With autoscaling on, a server Weft is removing is kept while it still runs apps, when it is the only one with room
  for an app that waits, and the app's deploy goes live there (#1850).
- `weft servers list` and a server's row on the dashboard say how much memory is free and which apps that is room for. A
  server is called full only when not even an app set to 128 MB fits (#1892).
- The activity log always says when Weft destroyed a server in your cloud account, also when something failed right
  after it did (#1894).
- Pages no longer load slowly while Weft looks after many teams' cloud servers at once (#1860).

### Known

- When autoscaling holds at your cloud account's limit and you also have servers of your own, the activity log and the
  mail name two different limits. The first, in the headline, is the account's own:
  <https://github.com/Weftsh/weft/issues/1857>.

## 0.1.31 (2026-12-28)

### Servers

- **An old address is let go only once none of your apps' names leads there**, however long the DNS provider takes to
  accept the change. The server an app moves away from goes on serving its visitors until then, and after
  `weft edge disable` the edge address is kept until then (#1791, #1809).
- A server Weft begins to make just as you connect another cloud account is no longer left running, and billed, in the
  account before it. While a server may still be made in the first account, the dashboard no longer offers to connect
  another one and leave that server behind (#1753, #1775).
- When an edge address stays billed after `weft edge disable`, because the DNS provider has not taken a change yet, your
  team reads why, once, in its activity log and by mail (#1812).
- When DigitalOcean may still hold an edge address that Weft lost track of, the alert says what to look for there: a
  Reserved IP attached to no server (#1775).
- A server judges a connection that an edge server passes on by one and the same list of your servers and their keys,
  also when that list changes at that very moment (#1794).

### Apps

- **An app deployed from a folder before you connected your bucket moves to another server once the bucket has its
  build.** Until then it stays where it is, a drain of its server is refused and says why, and autoscaling goes on with
  your other apps and servers. When your account is at its server limit, the activity log and the mail no longer say
  that only one server has such a build while Weft could not read whether you have a bucket (#1714).
- An app whose record cannot be read, as while Weft is being updated, no longer holds up your team's other apps: they
  move between servers, spread to more of them and take new deploys as before (#1817).
- The first builds after Weft was updated or restarted are handed to a server, go live and show their log as quickly as
  later ones (#1752, #1795).

### Webhooks

- A webhook address that can never receive anything, such as `localhost` or port 0, is refused as you enter it, and the
  refusal says what to change (#1730). It names the real reason also for a password that holds a `/`, `?` or `#`, and
  for a space or an unseen character before the `https` (#1782, #1804).

### Running your own control plane

- After you go back to an earlier release, what the later one was still doing with a server that has since failed no
  longer keeps its apps down, keeps them from moving again, or keeps the server from being removed (#1751, #1780).
- One app or team whose record cannot be read, as after going back a release, no longer keeps every other team's apps
  and previews from getting their addresses (#1748).

### weft.sh

- The tools on weft.sh always end on the answer to what the form says now, also when the answer to an earlier question
  comes late: the VPS sizing page, the Vercel calculator, the domain check, the Dockerfile generator and the vercel.json
  check (#1781, #1811).
- The domain tool says when a name can't be served over HTTPS, such as `www.shop.example`, and why, instead of
  recommending CAA records for it (#1798).

### Made ready, not to be used yet

- For when an app's memory can be set: a deploy that waits for memory says to update a server's agent only where that
  lets the app go there, also when you have a cloud account connected, and calls a server the only one with that much
  free only where it is (#1750, #1770, #1784).
- For when an app's memory can be set: with autoscaling on, a deploy that needs more memory than any of your servers has
  left gets a new server. The app moves there and the deploy goes live (#1822).

## 0.1.30 (2026-12-28)

### Servers

- **Connecting another cloud account looks first at what may still be made in the one before.** While a server your
  provider never answered about may still be made there, the change is refused for up to ten minutes. An edge address
  it never answered about is named to your team, as one that may still be billed there (#1724).
- `weft activity` always says when Weft gave up on a server that never called in, and why, before that server is
  destroyed, also when something went wrong as Weft wrote it down (#1717).

### Apps

- A promote and a rollback from the dashboard are answered sooner, in under half a second also where the database is
  far away (#1713).
- An app whose record cannot be read, as while Weft is being updated, no longer holds up the other projects' deploys
  while it moves to another server or while its team has no plan (#1686).
- Move from Vercel copies every domain of a project, up to the 100 a project may have, and names each one it leaves
  out. Before, it read only the first page of Vercel's list (#1732).

### Webhooks

- The line on a webhook that left an event out tells you to check that your receiver did not miss it, on the Webhooks
  tab and in `weft webhooks`, instead of sending you to its deliveries for a reason that may be gone (#1711).

### Billing

- The activity log always says when your team's plan went on or lapsed, or its last payment failed, also when something
  goes wrong just as it is saved (#1720).

### Made ready, not to be used yet

- For when an app's memory can be set: a deploy that needs more than the servers Weft makes in your cloud account have
  says so, with their size and what helps (#1722).

### Known

- When the address of an edge server may still be billed at DigitalOcean, the alert gives a name that DigitalOcean's
  console does not show: look there for a Reserved IP that no server uses:
  <https://github.com/Weftsh/weft/issues/1744>.

## 0.1.29 (2026-12-28)

### Servers

- **A frozen app wakes in the time its own start takes**, whatever another app's deploy or wake on the same server is
  waiting for (#1622).
- `weft activity` always says what Weft did with your servers, and why, also when something went wrong as Weft wrote it
  down: an app started elsewhere because its server failed, with the DNS records to change (#1621, #1702), a move that
  ended or was called off (#1673), visitors led to a server that still lacks a certificate (#1576), a drain that
  started or stopped (#1582), and an edge address that moved, was given back, or went with edge mode (#1636, #1669).
- An edge address left over in your cloud account is given back also when `--leave-servers` stopped halfway, whether you
  then connect another account or the same one again. Before, Weft told you to delete it by hand (#1687, #1704).
- A server's reports on its apps count as a sign of it, so a busy server shows as offline less often while it still
  works (#1590).

### Apps

- A request that comes while your app starts on a server is answered by a deploy that goes live meanwhile. Before, it
  could wait 30 seconds and get a 503 (#1657).
- A deploy begins to build sooner where the control plane's database is far away, and as soon for a team of many
  projects as for one of few. The first deploys after Weft was updated are taken on as quickly as later ones
  (#1585, #1602, #1675).
- A promote or a rollback reaches its server in about a second again, also right after another one while many servers
  ask Weft for work (#1685).
- One deploy whose record cannot be read, as while Weft is being updated, no longer holds up the other projects' deploys
  on its server (#1643).
- `weft activity` always tells a team that one of its domains moved to another team that proved it its own (#1592).

### Dashboard

- **Editing a variable asks first when it would remove its value from production or from previews**, so a value is no
  longer lost by unticking a box (#1653).
- The dashboard stays quick while many servers report on their apps: a page no longer waits behind them for the database
  (#1590).

### Webhooks

- A webhook says when an event was left out because 1,000 deliveries waited for it already, on the Webhooks tab and in
  `weft webhooks`, and `weft webhooks deliveries` says why each one failed (#1691).
- A webhook is sent `deploy.started` as soon as a build server begins a deploy, also when the build then fails there
  (#1690).

### weft.sh

- When one of weft.sh's tools does not start in your browser, we now hear of the error, so we can fix it (#1638).

### Weft's own checks

- Weft's own scripts are held to what the Python of a Mac reads, on every change. Nothing you use is different (#1571).

### Made ready, not to be used yet

- For when an app's memory can be set: an app that needs more than its server has left moves to one of your servers with
  room and answers all along, a deploy that waits says whether its app moves or why it stays, and Weft adds no server
  for an app that none it could add would hold (#1657, #1659, #1689).

## 0.1.28 (2026-12-28)

### Servers

- **Draining a server that the autoscaler is already emptying makes the drain yours**: production with a custom domain
  moves off it too, and the autoscaler no longer ends the drain (#1484).
- `weft activity` always says of each busy app that a failed server stopped serving it, also when something went wrong
  as Weft wrote it down (#1577).

### Apps

- A deploy is answered sooner, and a site is served sooner after its build, where the control plane's database is far
  away (#1547, #1535).

### Dashboard

- The dashboard stays quick while many servers ask for work: a page no longer waits behind them for the database
  (#1539).
- Every change you make in the dashboard, and every write sent with an idempotency key, is answered sooner where the
  control plane's database is far away (#1560, #1572).

### CLI

- `weft link`, `weft dev` and `weft deploy --folder` use the repository of the folder you give them, also when they are
  started from a git hook or anything else that sets `GIT_DIR` (#1551).

### Weft's own checks

- Weft's look at weft.sh and the dashboard after each deploy opens a page once more when the browser gave no picture of
  it, before it calls the page broken (#1538).

### Known

- On a control plane with a hundred servers or more and its database far away, a promote can reach its server some
  seconds later than before while many servers ask for work at once. It is answered as soon as before:
  <https://github.com/Weftsh/weft/issues/1532>.

## 0.1.27 (2026-12-27)

### Servers

- **On a server where you switched on sending Weft's own logs (`weft servers weft-logs <server> on`), its Weft agent and
  router now send them** to whoever runs your control plane. They can see that a deploy failed there and which one, or
  that an app did not answer, by its project and revision: never what your build or app said, the address asked for, or
  anything a visitor sent. It begins once the server has this release. Every server is off until your team turns it on,
  and `off` stops it (#1454, #1496).
- The autoscaler goes on looking after your servers when the record of what one of your apps runs is damaged. Before, it
  did nothing for any of them until the record was put right (#1479, #1498).

### Apps

- A promote and a rollback are answered several times sooner where the control plane's database is far away, and a
  deploy goes live a little sooner there (#1509, #1527, #1495).

### Dashboard

- The dashboard no longer slows down again and again in the minutes after an update of Weft when many servers are
  connected (#1488).

## 0.1.26 (2026-12-27)

### Dashboard

- **Each line under "Worth doing next" on your projects page leads to the place where that thing is done**, and a custom
  domain or freezing production is no longer suggested once you have it (#1363).
- "Worth doing next" no longer leads to a project it can do nothing for: a custom domain or freezing never to one that
  runs only workers or crons, and freezing never to a static site (#1378, #1408).
- Pages no longer load slowly while the control plane sends many teams' webhooks at once, clears the builds of removed
  previews, or gives up its SSH keys to many servers (#1436, #1389, #1370).

### Servers

- Weft gives up its SSH keys to your servers also when very many of them are due at once (#1386).

### Apps

- `weft activity` always says when a deploy's memory made production leave a server, and why, also when something failed
  right after it (#1432).
- Once an app's memory can be set, a deploy with another figure gets it on every server its production is spread over,
  and a server with no room for it stops serving the app and says so in `weft activity`. **Nothing sets an app's memory
  yet** (#1375).

### weft.sh

- The privacy page says which log lines are sent when you switch on sending Weft's own logs from one of your servers,
  and which never are. No release sends such lines yet, this one included (#1443).

### Weft's own checks

- The dashboard's checks are now shorter scenarios that hold on a busy machine, one of them tries that the freeze line
  passes over a static site, and the one for a browser that cannot keep its answers holds however late its code comes
  (#1384, #1438, #1405).

## 0.1.25 (2026-12-27)

### Servers

- **In the moment a server learns of a change, it no longer turns away what that change lets in.** Before, a call
  between your apps, a first visit or a certificate check could be refused now and then just as a new app, server or
  edge address was added (#1312).
- `weft servers weft-logs <server> on` lets a server's own Weft agent and router send their log lines to whoever runs
  your control plane, to help find why a deploy or a freeze went wrong. `off` stops it, and every server is off until
  your team turns it on. **No release sends such lines yet, this one included**: until a server has taken one that
  does, it sends nothing, and `weft servers list` says only that it is switched on (#1319, #1339).

### Apps

- Somebody you just let into a project, by name, bypass token, share link or address, is no longer refused in the
  moment a server learns of it (#1325).

### Dashboard

- **A page that could not be read says why and has a "Try again" button beside it**, so you no longer have to load the
  whole page again (#1317).
- Pages no longer load slowly for a second or two each minute while the uptime of every production is checked, nor
  while many uploaded folders that were never deployed are removed (#1295, #1346).

### Control plane

- The address of a new app or preview answers as soon on a control plane with many projects as on one with a few
  (#1343).
- Weft's own log lines sent to PostHog no longer keep a part of a token in a rare case where they did (#1337).

### Weft's own checks

- An app deployed with less memory than before is now tried through a deploy that works, one that fails and a move to
  another server: it answers all through, and your other apps get the difference. Nothing sets an app's memory yet
  (#1316).

## 0.1.24 (2026-12-27)

### Servers

- The first visitors after you switch on edge mode, or after another server joins the edge, are no longer refused a
  secure connection now and then (#1303).

### Dashboard

- **A deploy that goes to production says "Production" on an open page by itself, every time.** Before, a page that
  looked in the moment between the end of the build and the switch could go on without the word until you loaded it
  again. The list of projects could do the same (#1284).

## 0.1.23 (2026-12-27)

### Servers

- **After a server fails, an app started again on another server opens over HTTPS within seconds of the edge address
  leading there.** Every server is told where the address is about two seconds after the cloud has moved it. Before, that
  could take half a minute more (#1177).

### Apps

- A visitor who opens a site just as its app finishes moving to another server is no longer refused a secure connection
  now and then (#1218).

### weft.sh

- **The vercel.json checker says when a deploy would refuse your file, which key stops it and why.** Before, it could call
  such a file fully compatible. It also reads route patterns with counts in them, such as dates and UUIDs, and answers
  others while it checks a large file (#1207).
- The privacy page says that what your team does in Weft goes to PostHog under an ID that does not say who you are, and
  what was sent before that. The vercel.json checker tells our analytics only the names of settings Weft does not support,
  never a file's name or a domain from your file (#1200).

### Weft's own checks

- That the deployment before the newest still shows its preview's address is checked as before, now also once the newest
  one's run steps are drawn (#1265).

## 0.1.22 (2026-12-25)

### Servers

- **A Weft release that breaks the apps on a server is taken back there by itself.** A server whose apps answered before
  it took a release, and have not for ten minutes since, goes back to the release before, and the release goes to no
  more servers. This works from the release after this one on, as a server has to run 0.1.22 to look (#1126).
- When a server that lost its data has many apps to build again, it starts on each of them sooner, however many still
  wait (#1130).

### Apps

- Weft's uptime check no longer wakes an app whose front page is prerendered, nor keeps it from falling asleep (#1126).
- An app deployed with less memory is held to the new figure from its first second, also while its server still sets the
  old one aside. This is for when an app's memory can be set, which it can't be yet (#1162).

### Your own bucket

- **A removed preview's build leaves your bucket within ten minutes, and the images and pages its app cached go with
  it.** Before, they stayed for good. What production serves or can be rolled back to stays. Previews you removed
  earlier are cleared away too (#1192).

### Dashboard

- A page you have seen before is on screen sooner when you reload it or open it in a new tab (#1154). When its new
  answer takes more than a second, the page says how old what it shows is (#1053).
- A project's Settings tab and the Marketplace page have their data sooner (#1165). A project's full metrics and its
  whole log open as fast with fifty servers as with one (#1114).
- Pages and servers wait less for Weft's database when many of them ask it at once (#1083).

### Referrals

- Whoever referred you gets their credit also when Stripe's word of your payment was lost and the control plane was
  restarted many times since, however many referrals wait (#1164).

### weft.sh

- weft.sh remembers for 90 days where you first came from, so that signing in later still counts for the post or page
  that brought you. The privacy page says so. Visitors from the EU, the EEA, the UK and Switzerland are left out of it
  (#1121), and see the same words on every page while weft.sh tries out two versions of a text (#1196).
- The cron page no longer gives a `platform.json` for a schedule that a deploy refuses, such as one with a number too
  large to read, and says why in the deploy's own words (#1195).

### Weft's own checks

- The accessibility of a project's settings page, what each dashboard page asks for as it opens, and that no secret stays
  in the browser's storage are checked as before, now each part by itself (#1128, #1136).

## 0.1.21 (2026-12-25)

### Apps on several servers

- **An app that calls another app in its private network gets its answer while the other one moves to another server,
  whichever server the call comes from.** Calls from a server the app was not leaving were refused for about ten
  seconds, which was under "Known" in 0.1.20 (#1089).
- When a server that lost its data has many apps to build again, it starts on them sooner (#1115).
- A deploy takes the memory its project says at the moment a server starts on it. When the server has no room for more,
  that deploy waits, the version before keeps answering, and the server goes on with other work. This is for when an
  app's memory can be set, which it can't be yet (#1116).

### Previews

- **A removed preview's build is deleted from your server within a quarter of an hour**, so its disk is free again.
  Before, it stayed until the disk was nearly full. What production serves or can be rolled back to stays. A preview
  that was deployed from a folder by a team without storage of its own is kept nowhere else: deploy the folder again to
  have it back (#1000).
- A command run with `weft run`, or by a cron, never runs in part of a build that is being deleted: it runs in the whole
  build, or says the server no longer has it (#1000).

### GitHub

- A private repository deploys again after Weft's GitHub App was uninstalled and installed again on its account. Weft
  could go on asking the old installation, and say the repository was not found (#1094).

### Billing

- You get your credit for a friend who paid also when Stripe's word of the payment never reached Weft, within about a
  day, and for those missed so far too. If you run your own control plane with a restricted Stripe key, the key needs
  Read on Invoices and Write on Customers for it (#1120).

## 0.1.20 (2026-12-25)

### Apps on several servers

- An app that calls another app in its private network from the same server gets its answer while the other one moves to
  another server. Such a call was refused for about ten seconds, which was under "Known" in 0.1.19 (#1013).
- When a server fails and no other has room for all the memory its app has set aside, the app starts again with 512 or
  256 MB instead of staying down, and `weft activity` says so. This is for when an app's memory can be set, which it
  can't be yet (#996).

### Dashboard

- **A page you have not opened before shows its header, title and button at once**, and each part as soon as it is
  there. When you are signed out, the sign-in page is there at once (#1002).
- An id in the activity list, or in what Weft shows in a chat, is drawn letter for letter: an x between two digits no
  longer looks like a multiplication sign (#994).

### Previews

- When a preview has no screenshot, the reason still quotes what Chrome said, with the part of the address that is
  Weft's own left out (#1037).

### Billing

- When Stripe does not accept a control plane's settings, `weft billing checkout` and `weft billing portal` say whom to
  turn to (#1026).
- A referral is credited once, even when Weft stops in the middle of it and tries again days later (#1038).

### Privacy

- **[weft.sh/privacy](https://weft.sh/privacy) says what Weft keeps about you**, for how long and who else handles it
  (#1014).
- The events Weft's control plane sends to PostHog no longer name your team, your GitHub login or your project. They and
  its own log lines there name your team by an id that says nothing of who you are (#988, #1070).

### Known

- A call to another app in the private network is refused for about ten seconds while the app it calls moves to another
  server, when the calling app runs on a different server from the one it leaves. The app's own visitors are not
  affected: <https://github.com/Weftsh/weft/issues/1006>.

## 0.1.19 (2026-12-25)

### Servers

- **Weft gives up its SSH key to a server by itself** once the install has worked and the server's agent has called in,
  and `weft activity` says so. To let Weft keep it, connect the server with `--keep-key` or tick the box on the Servers
  page. Servers you connected before keep their key: `weft servers revoke-key <id>` takes it off. If Weft is restarted
  in the middle of this, the activity log still says which line may be left on the server (#914).
- `weft-uninstall` takes Weft's last four settings files off a server too, so the server's own podman and buildah look
  for images where they did before (#973).
- An agent that was killed in the middle of a write or a toolchain download no longer makes a later one fail (#976).

### Apps on several servers

- An app that runs on several servers, or has just moved to another, can call the other apps in its private network from
  each of them. This was under "Known" in 0.1.18 (#926).

### Previews

- **Remove a branch's preview from the project's Deployments tab.** The list says which deployments were removed, when
  and by whom (#929).
- When a branch is deleted on GitHub, `weft deployments list`, the dashboard and the MCP tool `list_deployments` say
  which day its preview goes (#970).
- A deployment that production leaves in a rollback keeps production's memory when it is started again. A preview that
  production served itself goes back to a preview's memory without a restart, once it uses little enough (#946).

### Dashboard

- **A page you have seen before is there at once after a reload and in a new tab**, for as long as you stay signed in,
  and then catches up. A setting you open right after a reload is changed from how it is now, never from what the
  browser remembered. An autoscaling choice that is refused goes back to how it is (#943).
- The Domains, Uptime and Metrics tabs of a project open faster (#984).

### weft.sh

- Links that stand alone, such as a guide's list of sections and the Marketplace's apps, are easier to tap on a phone
  (#934).

### Weft's own checks

- Weft's look at weft.sh and the dashboard after each deploy always ends with an answer, and names a page that never
  finishes (#963).
- The checks of agent updates, and of a server waiting for a deploy, no longer fail on a slow machine while Weft works
  (#945).

### Known

- A call to another app in the private network is refused for about ten seconds while the app it calls moves to another
  server, as in the releases before. The app's own visitors are not affected:
  <https://github.com/Weftsh/weft/issues/1004>.

## 0.1.18 (2026-12-24)

### Previews

- **`weft previews remove <project> <branch>` removes a branch's preview at once**, and so does the MCP tool
  `remove_preview`. Its address stops answering and its server runs nothing of it. Production keeps what it serves and
  can still be rolled back to (#826).
- The preview of a branch you delete on GitHub goes 7 days later, unless you push the branch again. Previews of
  branches deleted before this release stay until you remove them with `weft previews remove` (#920).

### Deploys

- **A new project's first deploy opens over HTTPS within about a minute.** It could take up to an hour (#894).
- `weft deploy --folder` takes a large folder also when the control plane's database is slow. This was under "Known"
  in 0.1.17 (#872).
- `weft link` in an app's folder of a monorepo links that app's project also when you reached the folder through a
  symbolic link. It linked the project at the repository's root before (#885).

### Apps on several servers

- **Visitors get their answer all through an app's move to another server.** Some got a 502 for a moment, which was
  under "Known" in 0.1.17, or "No app is deployed" as the move ended or when an app was first deployed on another
  server. An app that runs on several servers no longer answers some visitors with an error while it moves. Every
  release is now tested to keep an app answering over HTTPS all through its move (#844, #847, #903, #919).
- A busy production that spreads to another server sends visitors there only once that server has the app's
  certificates, so none is refused on the way (#813).

### Servers

- A server whose agent was stopped or killed as it started runs its apps in containers when the agent starts again
  (#886).
- A full disk no longer ends the router, which goes on freezing apps and renewing certificates, or stops an agent as
  it starts. Every line the two write in the server's log says how serious it is (#848, #875).

### Dashboard

- **A project's page opens faster**: its details and its list of deployments are each read in one go. Lists and
  project pages open as fast after a quiet half hour as in the middle of a busy one (#857, #890).
- **A deployment's row has one line to open**, with its run steps, what it runs and its build output together under it
  (#867).
- The Logs tab and a deployment's build output show only what your builds and apps printed, without the
  `weft:progress` lines Weft writes to itself. Pausing the logs holds the view still, as before, and a test now fails
  if it ever stops doing so (#854, #859).
- A project's settings stand under Deploys, Build, Running and Alerts, and the uptime mail settings that follow the
  team say what the team has. A project's variables come right under "Set a variable", with copying from another
  project and exporting an encrypted .env below them (#863, #864).
- The Servers page fills from the top, so nothing on it jumps. A server that waits for Weft's key says so first, and
  shows progress only once you press install. That progress, or why the install failed, is still there when you come
  back from another page (#815, #860).
- When you connect a server you can say that Weft keeps its SSH key after the install, and the server's row says when
  it does. For now Weft holds the key either way, until you revoke it (#774).
- Every button, folded line and link is at least 24 pixels tall, so it is easier to hit with a thumb (#774, #915).
- For voice control and screen readers, buttons are named by the words they show also while they work: Diagnose, Stop
  draining and Rotate key on a server's row, Make a server, every Save, and the one that changes where a service's
  backups go (#889, #899).

### Known

- An app that runs on several servers, or has just moved to another, can be refused when it calls another app in its
  private network, as in the releases before: <https://github.com/Weftsh/weft/issues/902>.

## 0.1.17 (2026-12-24)

### Deploys

- **A pull request's comment shows a picture of its preview's front page.** Before, it said that Chrome took longer than
  60 s. The comment says at once whether the preview answers, and the picture follows when it is drawn. A front page
  that redirects in the browser or opens a dialog gets its picture too (#784).
- A deploy whose repository host stops answering is given up after 20 minutes, or after 5 with nothing received. The
  notes of 0.1.12 said ten and two; how long it waits has not changed (#776).

### Apps on several servers

- While an app moves to another server, visitors that Weft's DNS leads there are no longer refused because the new
  server has no certificate yet: the app's names stay at the old server until it has. This was under "Known" in 0.1.16
  (#785).

### Apps

- **`weft metrics` and the Metrics tab show how near its memory limit your app comes**: how much its fullest instance
  used of what it may use, and when it is nearly full (#751).

### Dashboard

- **Pages wait for less.** Each asks for everything it shows as soon as it opens, and for each thing once. The list of
  your projects opens sooner, and takes as long for fifty projects as for one (#755, #810).
- The pages say each thing once and one button stands out on each. A screen reader can tell a server's security checks
  apart (#795).

### Running your own control plane

- Pages and commands answer sooner where the database is not next to the control plane: a read of it is one trip there
  and back, not two (#684).
- The new project form shows the address your app will get under your own domain, and `weft whoami --json` says that
  domain as `apps_domain` (#804).
- Every line your control plane logs about its own work has a level and named fields, so you can find what went wrong
  by its server, team or domain (#793).

### weft.sh

- Every page ends in links in columns, under Product, Learn and Open code, above the name Weft woven across the page.
  The pages are sent compressed, so they load faster on a slow connection (#809).

### Known

- While an app moves to another server, a visitor can get a 502 for a moment, as in the releases before:
  <https://github.com/Weftsh/weft/issues/834>.
- For a team with no bucket connected, `weft deploy --folder` of a large folder can fail with "uploads are unavailable"
  when the control plane's database takes longer than 12.5 seconds to store it:
  <https://github.com/Weftsh/weft/issues/869>.

## 0.1.16 (2026-12-24)

### Deploys

- **A deploy no longer waits behind another app's build while one of your servers has nothing to do.** With a bucket
  connected, an idle server with the same kind of processor builds it at once, its `release:` command included, and the
  app's own server puts it live. To keep a server from building for others, label it without `build`. Two deploys of one
  app are built one after the other with several build servers too, so their `release:` commands no longer overlap
  (decision 0094) (#503).
- **A deploy that waits says what it waits behind**: what the server is building, how many builds come first, and
  whether connecting a bucket would let another server build it now (#627).
- A deploy whose `git` ran out of time says what `git` had said by then, not only that it was stopped after 20 minutes.
  The token Weft reads your repository with is taken out of it (#543).
- When an app's start, its return from a freeze, its network, a snapshot, a Dockerfile's build or a preview's screenshot
  runs out of time, the reason also says what had been printed by then (#664).
- An app with a Dockerfile builds on a server whose agent was started by hand as root. Every such build failed with
  "Unknown assignment: Nice=10" (#701).
- `weft deploy --dry-run` names the server an app is moving to when nothing of it runs yet, not the one it leaves
  (#750).
- While some of production's servers have yet to build a deployment, the dashboard says whose visitors get the one
  before: only those servers' visitors while another serves the new one, all visitors where none does. The dashboard and
  `weft deployments list` name each server that is behind, not only the first (`also_moving_over` in the API) (#528).

### Apps on several servers

- **With autoscaling on, apps move off a full server onto an almost empty one**, one at a time, until no two are 30
  points of their memory apart. At the account's limit this makes room before Weft says that it holds. An app moves for
  this once a day at most; one that a custom domain pins stays, and so does one from a folder when no bucket is
  connected. `weft activity` names each move with both servers' shares, and `weft clouds scaling <cloud> dry-run` only
  says what would move (decision 0246) (#488, #742).
- **When an app moves to another server, visitors stay with the old one until the new one has the app's certificates**,
  for a day at the most. The activity log names any name still without one. With edge mode on, an app that moves to the
  server that holds the edge address is no longer refused over HTTPS while it moves (#753, #748).
- With no bucket connected, an app you deployed from a folder no longer keeps the autoscaler from helping a busy server:
  it moves or spreads the next app, and removes another quiet server (#742).
- When a cloud account is at its limit and one server is nearly empty, `weft clouds list`, the Servers page, `weft
  activity` and the alert say why no app moves there, and what would help. `weft servers drain` is named only where it
  empties the server (#596).
- Draining a server that runs an app deployed from a folder, in a team with no bucket, says at once why the app cannot
  move and what to do. It waited 45 minutes before (#600).
- `weft servers drain` and `weft servers undrain` no longer fail when a project whose app ran on the server was just
  deleted (#667).
- An app is never put on, or moved to, a server whose last free memory another app has just taken (#601).
- A server that joins in serving a busy production gets its HTTPS certificate while it is still starting, also when the
  app's first server cannot hold the edge address. Renewing it there no longer fails now and then (#640).

### Apps

- An app that is stopped for going over its memory says so in its log, with the limit it was held to, and a deploy that
  fails for it says why (#676).
- An app whose port another program held for a moment as it started now serves, and one that cannot says why in its logs
  (#746).
- An app woken just after its server's agent was started again gets its own memory, and is not started on a server it is
  moving away from (#723).

### Dashboard

- **Pages open sooner.** The list of projects no longer waits for the servers, nor for the name servers of your own
  domains, and is as fast for 50 projects with domains as for one. A project's page shows its name and tabs at once. The
  list of servers no longer gets slower with more servers or as other teams grow. Each page asks the database less, and
  a first visit downloads less JavaScript, the Servers page's the most (#740, #773, #750, #737, #764, #670, #690, #728).
- Nothing on the projects page jumps when the servers come, and a project's page on a phone jumps less while it loads
  (#740, #737).
- The lists of projects and deployments stay on the page when the control plane does not answer for a moment, say that
  they are old, and go on by themselves once it answers (#645).
- When the list of servers is old, each server says at what time it last called, instead of an age that keeps growing,
  and the timer of a build stands still while the list of deployments is old (#574).
- When the dashboard gets no usable answer, it says whether Weft could not be reached, the answer broke off, or
  something else answered in its place (#661).
- An open dashboard stops showing the old team's projects, servers and open forms as soon as it hears that you are on
  another team or signed out, and when you open another page if you are no longer on any team (#730).
- A long address, branch or program's name no longer pushes a page past the edge of a phone, taking its buttons with it
  (#565).

### CLI, API and MCP

- `weft servers connect` and `weft servers install` take `--keep-key` (`keep_key` in the API and MCP) to say that Weft
  keeps its SSH key to the server. `weft servers list` says where Weft holds a key, whether it keeps it, and how to
  revoke it (#727).
- `weft edge disable`, `weft servers diagnose`, a domain's status and alert mails give times as "2026-12-23 17:48 UTC",
  and `weft promote --help` says that a preview is built again first (#575).
- Opening a protected preview, signing in the CLI, connecting an MCP client or starting a team of your own while Weft
  cannot read its store says so, not that you are not allowed or not signed in. The activity log no longer says that you
  joined your team again (#668, #660).
- The domain check, on the API and over MCP, gives the record your own control plane's apps need: a CNAME under your
  platform domain, or an A record to your server where Weft does not publish its names in DNS (#739).
- The self-host installer, the agent skill and the API's descriptions name the address an app really answers at,
  `<project>-<scope>.<domain>`. The installer named one where no app answers (#738).
- On a Mac, the install command works right after a release too: until that release's Mac build is out, it installs the
  release before and says so (#743).
- The README no longer names an old release as the newest, and says that the `weft` command for a Mac is for Apple
  Silicon only (#712).

### Running your own control plane

- **When the control plane answers with a server error, its log has one line that says why**, with a request id that the
  error in PostHog carries too (#594).
- What the control plane logs while it answers a request has a level, the request's id and named fields, so you can find
  a line by its server, team or repository (#747).
- You can have the control plane's own log lines sent to your PostHog project with `WEFT_POSTHOG_LOGS=1`, and go from an
  error there to the line that says why by its request id. Off by default (#685).
- The first line a control plane writes as it starts says its version and the commit it was built from, such as
  `0.1.13+84464c4f0a1b`, also when a setting then stops it (#647).
- The log says which events the GitHub App is not sent, and where on GitHub to turn them on (#569).
- A control plane that bills through Stripe checks its webhook endpoint there as it starts and once a day. It adds the
  events that are missing when its key may, and otherwise says in its log which to add, or that the endpoint is missing
  or disabled (#621, #702).
- A browser's network panel shows how long each call to the control plane took and how much of that was its database.
  With a PostHog key set, each operation's event carries the same times (#770).

### Weft's own releases

- A new Weft release reaches more servers only once those before them have run it for an hour, and `weft agents rollout`
  says how long is left (#590).
- Ready for a later release, and not in use yet: a server that says a Weft release broke its apps goes back to the
  release before, with its team's other servers, and its team is told once, in the activity log and by alert mail, which
  apps stopped. No agent says so yet (#715, #765).
- Ready for a later release, and not in use yet: a preview that was removed stays away until its branch is deployed
  again, and is never put in production unless production can still be rolled back to it. Previews cannot be removed yet
  (#749, #756).
- Ready for a later release, and not in use yet: once a server has taken the edge address over from one that failed, a
  certificate refused until then is asked for again at once. Servers are not told yet that the address moved (#637).

### weft.sh

- No other site can show weft.sh's pages inside its own (#759).
- What you type into the compose converter, the .env checker and the cron reader stays out of weft.sh's analytics, as
  before, and a test now holds each of them to it (#710).

### Known

- With autoscaling on and edge mode off, a visitor can be refused for a moment while an app moves to another server,
  until that server has the app's certificate: <https://github.com/Weftsh/weft/issues/607>.

## 0.1.15 (2026-12-23)

### Control plane

- **A request made while the control plane restarts waits a few seconds and is answered**: a page, a command or an agent's
  call. It failed with a 502 before, each time weft.sh was updated (#553).
- **An install that is stopped because it says too much shows how it ended**: the last 200 lines Weft heard, as one that runs
  out of time does. It only said that it was stopped. If a server prints the install key its script carries, an install's
  output shows `[redacted]` in its place (#515).
- `weft activity` names the price you pay when a plan starts with a promotion code, as `weft billing` does (#554).
- A deploy's last step is called "Cutover", in the dashboard, the API and `weft deployments list --json`. It said "Cutover &
  TLS", and turned complete before the certificate was there (#562).

### Dashboard

- When a project's metrics are old, its charts say the times they run from and to, not "1 hour ago" and "now" (#561).

### Apps

- An app that was just deployed no longer answers "This app is not answering" to its first visitors now and then, on a
  server that runs apps as plain processes, without containers. The agent could take another program's answer on the
  app's port for the app's own, and send visitors there before the app listened (#532).
- When an app does not answer, the router's log on the server names the address it tried (#532).

### Servers

- An agent in a container, or on a cloud machine whose root may not raise the hard limit on open files, now uses all that
  limit allows. It stayed at the lower limit it had started with (#555).

## 0.1.14 (2026-12-23)

### Control plane

- **Promoting a preview builds it again as production's**, with production's variables and its own `WEFT_TOKEN`, and
  production serves it once that build is ready. It ran with the preview's before, so an app that checks its background
  jobs as the guide says refused every one. The preview stays as it was. A preview deployed from a folder cannot be
  promoted: deploy the folder to the production branch. If production runs a preview you promoted before this, promote it
  again: `weft app-key show <project>` says whether it does, and gives the command. A rollback passes over it (decision
  0248).
- **`weft app-key rotate`, and a change to production's variables, deploy a promoted preview's code again** where that is
  what production serves, not the production branch's code from before it (decision 0248).
- **A new app goes to a server with nothing to do**, not to one that is in the middle of a build because it has more free
  memory. Several new apps deployed at once spread over the servers that are free, where one server got them all and built
  them one after the other. `weft deploy --dry-run` names the server by the same rule. An app that is placed stays where it
  is (decision 0247).
- **Stripe's webhook is answered at once**, also while the team's plan is being changed or Stripe is slow. Weft keeps the event
  first and does what it is for after, trying again by itself until it is done, so a payment or a cancellation is no longer
  lost to a webhook that timed out. The log names an event that has to be tried again, by its type and id (decision 0087).

### Projects

- **A refusal that says from when something can be done gives a time a person can read**: `2026-12-24 22:42 UTC`, rounded
  up to the minute, where it was `2026-12-24T22:41:42.646Z`. That is one share link more than a project's 750, and the
  edge address that is not given back yet. The dashboard keeps such a time on one line.
- The refusal of one share link too many says what `weft access allow`, its way round, opens: every preview of the project,
  and production where it asks for sign-in, until you take them off with `weft access deny`.

### Apps on several servers

- **An app deployed from a folder now moves, spreads and fails over**, where your team has a bucket: another server takes
  its build from there. Before, a move or a drain waited 45 minutes and was cancelled, and when its server failed the app
  had nothing to run. Where the bucket does not hold the build, the move stops at once and `weft activity` says why. It
  works between servers whose agents run this release (decision 0096).
- With edge mode on, the address moves first to a server whose agent says that its router passes on every app. A server
  that has just joined, or that cannot fetch its routing table, may not do so yet: it takes the address only when no
  server that does can, and never from a quiet server whose router answers. Until your servers have this release's
  agent, the address moves as before, but a quiet server whose router answers keeps it past 0.1.13's five minutes
  (decision 0086).

### CLI

- **`weft blobs put` and `weft blobs get` say that a file is over 5 GiB before any of it is sent or downloaded**, with its
  size, and exit with 3. An upload was refused by the bucket only once it had begun, and a download stopped after 5 GiB
  with "cannot write". 5 GiB is S3's own limit for a file sent in one piece.
- **A large file on a slow link is no longer cut off after 12 hours**: `weft blobs put` and `get` wait as long as the
  file's size takes at 32 KB a second, and two minutes more. A small one is given up on after those two minutes where
  the bucket has stopped answering, not after 12 hours.

## 0.1.13 (2026-12-23)

### Control plane

- **`WEFT_DATABASE_MAX_CONNECTIONS` is now every connection the control plane opens to its database**, 10 unless set. It
  opened up to 20 more for teams' locks. If you set it to 2, 3 or 4, set it to 5 or more before you update: it does not
  start with fewer (decision 0244).
- Servers' calls are no longer refused from half an hour after the control plane starts, where its database allows about as
  many connections as it was told to open. Edge mode, checkouts and finished deploys no longer fail before that either.
- With PostHog set, a 5xx answer names what failed: no database connection to be had, a lock, or something else.
- **`weft login` gets its token once GitHub confirms who pressed "Sign the CLI in"**, also in a browser that is signed in
  already. GitHub asks which account you are, and only the one that asked is let through (decision 0013).
- **An MCP client that may do everything you can is let in once GitHub confirms who pressed "Allow"**, also in a browser
  that is signed in already. The client gets its code only when GitHub names the account that asked. Letting one in to
  read stays one click. Tests hold each way this could go wrong, from a model of it (decision 0161).

- **A deploy is never built on two servers at once** where a build server builds for the others. Asked for in the same
  moment, its build ahead and its own job could go to a server each, and its `release:` command ran on both. A build
  server that goes offline part way holds the deploy back until its turn runs out, half a minute (decision 0094).
- **The autoscaler counts the memory waiting apps need together.** Three new apps that each fit into the same last gap
  counted as none waiting, and no server was added for the two that do not fit. Apps of a failed server take the room
  there is first, then new apps, the oldest deploy first (decision 0025).

### Dashboard

- **A member is added from the Team page once GitHub confirms who adds them**, also in a browser that is signed in already.
  "Add" goes to GitHub, which asks which account you are, and only the one that asked adds anybody. A browser's session is
  refused `members.add`: the answer is 403 and names `weft members add`, which works as before with your own token, as MCP
  does. A page that was open before the update shows that message until you reload it. Tests hold each way this could go
  wrong, from a model of it (decision 0042).
- A browser's session is refused making a token (`tokens.create`) and running a command (`runs.create`), as it is
  refused reading a project's variables: the answer is 403 and names `weft tokens create` or `weft run`, and the
  activity log has the refusal. Nor is it given again, under an idempotency key, a token its person's CLI made. "New
  token" on the Team page writes the command instead, to run where you ran `weft login`, and the list shows the token
  within seconds. Your own tokens, agents' and the operator's may do what they could. A test asks for both with a
  session, in every form they take.
- **A browser's session is no longer given a server's install script**, which holds the key that enrols the server: the
  API answers 403 and names `weft servers install-script`. A server's row shows the command that installs it over your
  own SSH instead, with its user, host and port. Your own token still gets the script.
- While the control plane restarts, a page that cannot read from it says that it did not answer, and to try again in a
  moment. It showed an empty red box.
- The Servers page and a project's Metrics show an answer however late it comes, or why there is none. When the control
  plane took more than five seconds to answer, the Servers page said "Loading servers…" for good, and a page already open
  went on showing its old list as if it were live. Now a first answer that takes more than ten seconds says what is slow,
  and when a later one is late or fails, what the page had stays, with a line that says it is old and when it was read.
  An answer that has not come after a minute is asked for again.
- A server whose router does not answer the Metrics page within a minute is named there, and the rest are shown.

### Projects

- `weft env export`, and the same in the dashboard, mails variables only to an alert address confirmed at least 12 hours
  ago, as long as a browser stays signed in, whoever asks. A team that names its first address waits that long for its
  first export: until then the refusal says when the address can be used, and `weft env pull` reads the variables with a
  token. Alerts are mailed to an address as soon as it is confirmed, as before (decision 0200).

### Platform

- **Debian 13 works again.** Since 0.1.8 installing Weft on it stopped at "pasta does not acknowledge TCP keep-alives", and
  an agent already there could give no app a network: its pasta prints no version where a program reads it. Weft now asks
  the package.
- A Dockerfile's build has a network and a view of the disk of its own (decision 0220): like an app, it reaches the
  internet and not the server's own loopback, its other apps or its cloud's metadata service, and it finds the server's
  programs, read-only, and its own project's files, and no sign-in to a registry. A project's production and its
  previews each keep their own layers and `RUN --mount=type=cache` folders on the server. A base image is still pulled
  once for the server, and a build is given those its own project's Dockerfiles name: by no name does it find one that
  another project's brought there, nor production's build one that a preview's did. So a branch cannot change what
  production's next build starts from. An image a private registry keeps still builds as before, but for one for another
  platform than the server's or named in a way Weft does not read (decision 0220). Each project's first build after the
  upgrade starts with nothing cached, once. On a server whose agent Weft's script did not install, clear the store every
  project shared, once, as that agent's user: `buildah rmi --all` (docs/self-hosting.md). A base image no project is
  built from any more goes a month after its last build, or sooner where the disk is short.
- A project's Dockerfile path may not end in `.in`, a name buildah puts through a preprocessor first; the setting says so
  when it is refused.
- A Dockerfile or an ignore file larger than 32 MB fails the deploy, which says so.
- A Dockerfile's build can no longer take a server down: it is stopped past a hard memory limit or 4,096 processes, its
  `RUN` steps are held to the CPU and memory limits buildah already was, and at its time limit, or when the agent
  restarts, all of it stops, background processes too (decision 0194).
- No app, build or one-off command reaches the metadata service of any cloud Weft knows: Azure's, Alibaba Cloud's, and
  the IPv6 ones of Oracle Cloud, Akamai, Scaleway, Hetzner and OpenStack are refused as AWS's and Google's were (decision
  0179). A firewall in each app's and build's own network refuses them all, not its routes alone, which a program could
  step around. Running apps are held to it as the agent upgrades, with no restart. And on a server whose kernel has no
  IPv6, a pasta from 2025 or later makes an app's network, where it refused to.
- The newer pasta an agent installs on a server (decision 0202) is downloaded to a folder made for it alone, closed to
  the server's other users.
- The app SDK is called `@weftsh/app`, after our organisation on npm. It was never published under the name the guide gave
  before, so no app has it to rename (decision 0105).

### Apps on several servers

- **With both x86_64 and aarch64 servers, a build is handed only to a server that can run it.** A build server builds for
  servers with its own kind of processor, and a server with no such build server builds its deploys itself. The autoscaler
  neither moves nor spreads an app to a server of the other kind: `weft activity` says when that keeps a server it would
  have removed. It counts for a server once its agent runs this release (decision 0094).
- The autoscaler moves an app off a busy server only to a server labelled for it: production to one that takes `prod`,
  previews to one that takes `preview`. It could move a production to a server you keep for previews or builds. With no
  such server quiet, it adds one, or holds at your limit, and the activity log says so (decision 0093).
- With edge mode on, a third server that takes the edge address answers for every app from the first connection. It
  answered only for the apps it ran itself, over HTTPS, until its agent had read where the others run, which it could not
  while the control plane was out of reach. Each server that may come to hold the address is now told ahead of time, and
  your other servers believe it about who a visitor is (decision 0086).
- With edge mode on, a server that hands the edge address on goes on answering for every app until your cloud provider has
  moved the address. While the provider was slow, out of reach or refused, visitors still arrived at a server that drained
  or lost its `prod` label, and it refused HTTPS for every app it does not run (decision 0086).
- With edge mode on, a server is removed only once your cloud provider has moved the edge address away from it. The
  autoscaler waits for that, and `weft servers destroy` leaves the server draining and says to ask again. Such a server
  was no longer told of new deployments, and refused them to the visitors who still arrived there (decision 0086).
- `weft rollback` and `weft promote` say "now serves" only where production's server said so. Otherwise they say that it
  moves over at once if it still has that deployment's build, and builds it again first if not. `weft deployments list`
  and the dashboard say which deployment visitors get meanwhile and, where that build failed, why; the activity log has a
  line for the first failure (decision 0222).
- What a server says of its apps is kept up while it builds. An app's state was left out of the dashboard once a build had
  run for three minutes (decision 0222).
- With edge mode on, a server whose agent cannot reach Weft keeps the edge address while its router answers: for five
  minutes where another server can take it, and for as long as no server's agent reaches Weft. It lost the address after
  a minute, though it served its visitors, and with every agent out of reach the names left the address altogether. A
  server whose router does not answer either is replaced as before, at most 10 seconds later, and the activity log says
  which it was. A control plane that has just started waits a minute before it moves an address for quiet.
- In edge mode, an app that calls another app of its team by its public name over plain HTTP is answered as anybody else
  is. From one of the team's edge servers it could get "No app is deployed at" that name, where the app runs on another
  server (decision 0086).

## 0.1.12 (2026-12-22)

### Control plane

- **If you run more than one control plane on one database**, stop the old ones before the first of this release starts, or
  restart the new ones once the last old one is gone. Beside an older one, a new control plane may otherwise go on moving
  servers to the release before (decision 0069). One control plane, restarted as usual, needs nothing.
- Two changes to who may open a project's previews made at the same moment are both kept, as are two to when it freezes or
  how it builds. The second undid the first: of two people taken off at once, one could still open them.
- The control plane no longer copies all its settings several times for each request it answers.
- The keyless tools hold a visitor to thirty calls a minute of each tool by where they are, not by what a header says.
  Behind a proxy of your own, name it in `WEFT_TRUSTED_PROXIES` for each visitor to have a rate of their own. On
  weft.sh visitors go on sharing one for now (decision 0211).

### Deploys and previews

- A production build that finished as the control plane stopped goes live once it is back, even with its server gone
  (decision 0040).

### Hosted plan

- `weft billing checkout --promo-code <code>` starts the plan with a promotion code from the terminal, as the
  dashboard's Plan tab does. A code Stripe does not have is refused, and the link given before still works.
- A referral's credit no longer writes over a plan paid for at the same moment, and a checkout opened with a promotion
  code closes the payment link given before it, so a team cannot pay for two plans. A mistyped code closes nothing.
- What Stripe says of a plan is taken only when all of it is there. An answer that leaves out its price, its status or
  what is paid for changes nothing: the plan stays as it was, the control plane's log names what was missing, and
  Stripe is asked again. Before, some gaps read as a plan that had lapsed, or as a price that was the plan's.
- Two servers are free without a card, however many are added at the same moment: before, servers connected or made in
  a cloud at once could each find room for one and all stay. A team that has more keeps every one.
- A plan that ended or changed at Stripe is found out even when Stripe's word of it never arrives: as someone opens the
  plan, as the team asks to pay, and once its month is over. Before, such a team stayed on a plan that was no more, and
  was told it had one when it wanted to pay again.
- The person who referred a team is credited when that team first pays, whichever of Stripe's messages about the payment
  comes first. Before, the credit was usually missed until the next month's invoice, or for good. Operators: your
  Stripe endpoint must send `invoice.paid`; the control plane names the events it needs as it starts.
- A referral credits what the referred team's first invoice collected, at most the plan's month of $5: a friend who pays
  in full still earns their referrer a free month, one who paid $1 with a code earns them $1. The dashboard's Referrals
  tab and `weft referrals` say what was earned in dollars.
- A team can pay again when Stripe no longer has the customer or the plan kept of it (deleted in Stripe's dashboard, or
  an operator who moved from test keys to live ones), once its plan is off. Before, every try was refused.
- One app at a time is free without a card, and that is now held to however the deploys arrive: of several asked for before any is live
  (a push to a repository three projects build), the first to go live is the free one, and the others end saying they
  need a card, in `weft deployments` and the activity log. Deleting that app makes room for another, as before.
  Everything a team has live stays live, and a team on the plan notices nothing.
- Many of a team's deploys ending at the same moment no longer keep the control plane from answering other teams. They
  end one after another, and a server whose turn is far off reports its deploy again by itself. A person who opens a
  checkout at such a moment is told to try again.

### Dashboard

- The red button of a dialog that asks before something goes keeps a long name inside the dialog, on as many lines as
  it takes: it ran out over the dialog's edge, on a desktop as well as a phone.
- The heading of a running deploy or server setup lines up with the steps under it.

### Marketplace

- weft.sh/marketplace is one list to read: what an app needs, and the services for it, a line each. It says once that
  none can be installed yet, where each of the twenty-one had a badge and a button of its own. The search and the
  category menu are gone from it: the whole list is a screen and a half, laid out by category.
- **Marketplace** is in the dashboard's main nav, all four of its links on a phone too. Its page has your team's services
  first, then the catalog, a line each, and says that none of it can be installed yet and what to do until then.
  A service's backups can be read again once shown, so one just asked for can be restored without loading the page anew.
- Every Marketplace app has a page of its own at **weft.sh/marketplace/<slug>**, linked from its name in the list: why to
  run it on your own server, what will run there and how it will work. Each says first that it cannot be installed yet,
  and opens on a drawing of the plan: your app, the service beside it, and what is not there yet dashed. Self-Hosted
  Neon's also shows how to give a project's production the Postgres you have today.

### Your own bucket

- A server runs, or builds from, only what the control plane sealed. What servers keep in your bucket to be used again (a
  deploy's build, the cache the next build starts from, an app's image and page caches) now carries the control plane's
  signature, which it gives only to a server that runs or built that app. Anything else there is left alone: the deploy
  is built from its commit, or a build starts with an empty cache, and the deployment's log says why. The builds of live
  apps are sent again once, sealed, and each project's next build starts from nothing once. A live app that wrote files of
  its own into its build is the exception: that is no longer the build that was deployed, so it is not sent again, and
  another server builds the app from its commit until its next deploy, and one deployed from a folder, which has no
  commit, stays on its server until then (decision 0227).
- Of a Next.js app's `.next/server`, only the pages it rendered go to the bucket and come back, never its code.
- An app started on another server finds every page and image it had cached. They come back several at a time, and two
  that both had to make the same folder lost one of them, to be rendered again.
- A server's agent removes, as it starts, the archives an agent stopped mid-way left behind, up to 5 GB each, which
  nothing removed before; and it reads nothing in your bucket past the most it may be, 5 GB for a build or a build cache.
  One that packs to more is not sent, and the log says so.
- `weft servers remove` and `weft servers destroy` (the dashboard and MCP too) name the bucket's key the server was handed,
  and what to do if you no longer trust the server: that key works until you replace it. A new row in
  [a secret has leaked](docs/self-hosting.md#a-secret-has-leaked) lists everything such a server may hold.

### Marketing site

- Four new tools at weft.sh/tools, each working in your browser alone, with nothing you type sent anywhere:
  - `/tools/paas-bill-calculator` adds up a month of your apps on Railway, Render and Heroku, at the prices they
    publish, beside Weft on a server of yours, databases on every side, and says so where Weft costs more.
  - `/tools/compose-to-weft` turns a `docker-compose.yml` into the `weft` commands that make its projects, and says what
    stays behind.
  - `/tools/env-linter` finds placeholders, short secrets and addresses only your laptop knows in a `.env`, then gives
    the commands that set the rest, asking for each secret so none is left in your shell's history.
  - `/tools/cron-healthcheck` reads a cron schedule in words with its next five runs, and writes its `platform.json`.
- The header keeps to one row on a laptop: its button dropped onto a second where the fonts arrived late. Starter and
  Server hygiene are in the footer and at /docs.
- **/starter**, **/server-hygiene** and **/tools** open on what they are about: the starter's three projects as Weft lists
  them, two servers with their updates waiting, and a call an agent can copy. The terminals on the first two show what
  Weft really printed. A command is copied as a shell runs it: without the `$` drawn before it, and with no empty line
  cutting it in two.
- weft.sh/starter shows how a Vite and React site, a Hono API and a BullMQ worker in one repository deploy as three
  projects, command by command. The starter's own repository is not public yet, and the page says so.
- weft.sh's header keeps to one line on a wide window, and its pages keep their shape, when the site's fonts come too
  late to be used. Between a phone and a tablet the header no longer runs past the edge.
- "Copy" on weft.sh's tools is as wide as its word, the badge tool's page lines up with the rest, and the Dockerfile
  tool's introduction has its two lost spaces back.
- On a wide window, the settings' names in weft.sh's self-hosting guide stay whole in its tables.
- On a phone, the hosted way in weft.sh's quick start no longer sits on the rule under it.
- An address weft.sh has no page for answers with one that says so and leads on, not an empty white page.
- The domain checker, its API and its MCP tool name the address an app answers at, `<project>-<scope>.weft.cx`, for a
  custom domain's CNAME. They named `<project>.weft.sh`, where no app answers: if you made that record, `weft domains
  list <project>` prints the right one (decision 0195).
- weft.sh says only what you can use today: the Marketplace's page says none of its apps can be installed yet, Pricing
  that SAML sign-in and SCIM are not built and Teams has no price, Move from Vercel that a sensitive variable has to be
  set again. The push on the home page is one Weft really answered, and the starter's commands deploy all three of its
  apps, the worker with no port to wait for.
- A first visit to weft.sh on a home or office network is set in all four of the site's faces: its italic and its medium
  came too late to be used, and the browser stood others in for them.
- `weft projects create`, `get` and `update` print a Dockerfile's path apart from its label (they said
  `dockerfileapps/web/Dockerfile`).

### CLI

- `weft env set` takes a value that starts with a dash, such as a private key, and no error of `weft env` prints what
  was typed: it used to refuse such a value and show it whole. A misspelt flag is still refused.
- A file written by `weft env pull`, or mailed by an encrypted export, is safe to `source`: the shell used to run what
  a value has in backticks, cut it short at an `&` and read `\n` for a line break. Next.js and Vite read a value with a
  `$` in it as before. They no longer add a backslash before a `"` or a `\` in a value with no `$` or `'`, and now do
  before a backtick in one that has either. A value with an `&` is now in quotes, and one of several lines on several,
  which a reader that takes each line as it stands, such as `docker run --env-file`, sees.
- `weft deploy --folder` packs only what is in the folder: nothing behind a link that leads out of it, and nothing
  `.gitignore` leaves out where git cannot read the checkout, which it now refuses with git's own words instead of
  packing every file. `weft link`, `weft dev` and `weft deploy --folder` run no program a folder's git settings name.
- `weft login` and `weft logout` say when your saved tokens cannot be read, and leave the file as it is, instead of
  taking it for an empty one and losing the tokens in it.
- `weft link` and `weft blobs get` never write through a link a repository put in the way of the file they write.
- `weft dev` runs nothing that a teammate's setting names before your app starts: preview variables that steer the
  programs on your machine (`NODE_OPTIONS`, `BASH_ENV`, `npm_config_*` and the like) are left out and named, and
  `--allow-env NAME` gives the app one. A dev command set on the project, not in the repository, is shown and runs once
  you say so with `--accept-command`; it is remembered until it changes.

### Platform

- **Claude on the web can read your projects** ([decision 0241](docs/decisions/0241-mcp-from-the-web-to-read.md)). Add your
  control plane's MCP address there as a connector: a page says that claude.ai asks, and lets it read every project or
  those you tick. It sees deployments, build logs, logs, metrics and uptime, can change nothing, and is never shown a
  variable. An agent there can find out why a deploy failed.
- Any MCP client you sign in can be let in to read alone. `weft tokens list` and the dashboard say what each may do.
- **Signing in at `mcp.weft.sh` works.** An MCP client told to connect there was sent to sign in for another address, and
  refused to; only `app.weft.sh/v1/mcp` worked.
- MCP clients of the newest revision, 2026-07-28, work with Weft, beside every one that worked before
  ([decision 0238](docs/decisions/0238-mcp-newest-revision.md)).
  - One that can ask you does, before a tool deletes, replaces or hands something out, and shows you what it was given.
  - One that can open a page sends you to the dashboard for a secret, so that no chat holds it.
  - One that can wait is told how a deploy or a command stands until it ends.
  - It can show your deployments, your servers and the calculators as pages in the chat, and read playbooks for deploying
    a repository and for moving here from Vercel, Railway or Coolify.
- A server a release behind its control plane keeps to a project's access policy when it names somebody in a way that
  server does not know: that name lets nobody in, and changes nothing for the others the policy names. One that the
  control plane itself does not know is shown as it is kept, and `weft access deny` takes it off in those words.
- One project, server or setting whose stored record a release cannot read costs itself alone, and never the lists it is in.
  It is left out and named in the control plane's log, once; one that guards something (a firewall, an access policy, a
  takedown) stays shut. A firewall with a rule the release cannot read shows two rules in its place, blocking `0.0.0.0/0`
  and `::/0`, and refuses everyone. The rule itself is lost with the first change made to that firewall there: take the
  two blocks away and set the rule again.
- A project whose root directory a release cannot read builds nothing until it is set again, from its repository or from a
  folder (`weft deploy --folder`): each deploy fails naming it, before anything is fetched.
- A project's root directory is kept without the spaces and slashes at its ends however they are mixed (`web /` is `web`),
  and one that leaves the repository written that way (`.. /`) is refused.
- A project has at most 100 bypass tokens, 750 share links and 200 names in its access policy. One more is refused as a
  conflict (409, exit code 6), saying what to do; a project that has more keeps them. A share link counts until a day
  after it runs out, revoked or not: revoking one makes no room, and the refusal says from when the next can be made.
  Nothing caps how many branches a project has previews of yet. An agent token for previews can now revoke a bypass
  token that opens previews alone, so a script can clear up the ones it made.
- Connecting a cloud account again with a token that does not see the servers Weft made there, or the edge address,
  is refused: a token of another account made Weft forget servers that went on being billed. `weft clouds connect
  --leave-servers`, or Connect all the same under the refusal in the dashboard, connects it for an account that is
  really gone (decision 0171).
- Every cloud account a team has connected is looked after, not only the one its autoscaler works in: a server whose
  making was cut short is settled, and one retired is destroyed, whichever account it is in and whether or not that
  account's autoscaler is on.
- A provider that will not destroy a server no longer stops the autoscaler: it goes on adding servers and looking after
  the others, says once why that one still stands, and mails it to the team's alert addresses, once however its answers
  change.
- The autoscaler gives up on no server in a cloud account set to `dry-run` (`weft clouds scaling <provider> dry-run`).
  It says which one it would have given up on and destroyed, and that the server is billed until you destroy it. A
  server you removed is still destroyed there.
- `weft edge enable` turns edge mode on only once the provider has routed the address to a server. When it will not, the
  command says why, the address is given back, and your apps stay where they were; before, every name went to an address
  that led nowhere. A server in a region the address cannot be routed to neither holds it nor stands by.
- An edge address that is turned off is given back to the provider only once Weft's names have left it, even where the
  DNS provider cannot be reached for a while. `weft edge disable` and the dashboard list each custom domain whose A
  record may still be that address, with the record to make in its place.
- The last server carrying the edge address can be removed: it is destroyed once no other server can take the address
  and two minutes have passed since Weft's names left it, and the next server you add is given it. It was retired,
  billed and never destroyed until edge mode was turned off.
- An address a cloud provider made for an edge that never came on is given back, and billed no more: when the provider's
  answer was lost, when it did not take the address back at once, or when Weft stopped half-way. Such an address was
  billed for ever and shown nowhere. One the provider keeps is named in the answer and mailed to your team, and so is an
  address DigitalOcean, which names none, may have made. A Vultr key needs `network.reservedip.List` for this.
- Disconnecting a cloud account is refused while a server is being made in it, even at that very moment. Before, a server
  the autoscaler started just then was made, and billed, in an account whose token Weft had forgotten.
- What a cloud account costs a month at most counts each server at its own price. After you picked a smaller size, Weft
  counted the larger servers it still ran at the smaller one's price, and named less than you were already paying.
- Signing in reads every organisation and team GitHub lists for you, not the first hundred, so a preview that lets in one
  of the others opens. Weft also finds its own comment on a pull request however many comments came before it, and edits it
  where it added another at every deploy.
- A rewrite in `vercel.json` leads only to a path of your own app. A destination with no slash at its start is read
  from the site's root, as Vercel reads it, with a warning on the deploy.
- A redirect, header rule or middleware in front of a path holds for every way of writing that path, one with `..` in it
  too, and a redirect that tidies an address never leads off your site.
- Files are sent as they are read, so many slow downloads of a large file no longer fill a server's memory.
- `/_vercel/image` gives an image only to a visitor your redirects, routes and middleware would give it to, and
  answers for nothing but images.
- A server makes a few images at a time and keeps up to a gigabyte of them. While it is busy, your own image is
  sent at its original size, and one from another host is answered `503` for the browser to ask again.
- The router remembers the routes and the kept pages only of the deployments an address leads to, where it kept in
  memory those of every one it had ever served.
- A page a function renders once for everyone (SvelteKit's, Astro's and Gatsby's ISR) is rendered from the path and
  query it is kept by, so every visitor is sent the page of the address they asked for.
- An agent that cannot note its new release's trial (a full disk, a power cut) keeps running the release it has,
  and tries again. It used to move first and note after, so a release that would not start stayed for good.
- A repository host that stops answering no longer holds up a server's deploys. A clone is given up after ten
  minutes, or two with nothing received, and the deploy says so; the next one goes ahead.
- What an app prints no longer fills its server's disk. What was sent is let go of; of what was not, each process keeps
  256 MB, as much as a project's whole log does, and a line says how much is missing past that. All of it goes when the
  app is stopped. A server short of disk counts it when it looks for the app that is filling it.
- An app that wakes from its snapshot goes on in its log where it was. What it had printed before it slept used to be
  sent again each time it woke.
- What an app prints as it crashes is sent before it is started again. The restart used to come first and clear it, so
  the log could lack the reason.
- Private keys, certificates and other variables of several lines are taken out of build and app logs line by line.
  Before, only a value printed on one line was.
- Apps freeze and wake again after an agent's listener has failed: the agent restarts itself, where it used to run on
  with every frozen app answering an error.
- Firewall rules, revoked share links, removed members and rollbacks to a deployment whose build the server still has
  reach visitors within seconds while the server builds something, and an app that crashes meanwhile is started again.
  They used to wait for the build to end.
- A rollback to a deployment whose build the server no longer has costs no visitor an answer, and takes effect only once
  that deployment is built again: until then, and while that build fails, visitors go on getting the deployment you
  rolled back from, and a line in the project's log says so. Production used to be down for as long as that took.
- An idle app freezes again after a visitor left while it was waking. One who closed the page in that moment kept
  the app running, and its memory taken, until the server's router was next started.
- A certificate authority that stops answering no longer holds up every other certificate on a server: each thing
  asked of it has a minute and each check 90 seconds, then the next domain has its turn (decision 0018).
- Reading a project's whole log no longer slows the other apps on its server. Eight may read one project's at a time,
  the next is asked to come back in a minute, and one who takes nothing for ten minutes is let go (decision 0085).
  `weft logs --whole` reads every server's part from the start, however long another's lines take to print or to read
  in a pager; what waits its turn is kept in the machine's temporary folder until the command ends.
- A server whose disk is full for a moment keeps the minutes it could not write, of metrics and of the access log,
  and writes them once there is room, for up to 15 minutes; its apps are scaled as before meanwhile (decision 0099).
- One address may hold 8,192 of the 65,536 connections a server's router has room for, so no one visitor can take them
  all; a proxy in `WEFT_TRUSTED_PROXIES`, Cloudflare and the team's own servers are not held to that (decision 0204).
- Ten minutes after a deployment's last address is gone, its server's router lets go of what it knew of its visits
  (when the last one was, whether the app slept) and of which of its cached pages were out of date. That grew with
  every preview the server had ever served, and with it a report the router writes every second.
- Revoking a share link or a bypass token, removing a member or protecting production also closes what they had open,
  within seconds: WebSockets, streams of events, and any other answer still arriving that gave no length.
  Before, those went on until they ended by themselves (decision 0186).
- Apps are left running when a server cannot say for a moment what runs on it. The agent took them all for gone, and
  stopped and started every app at once (decision 0034).
- The `vercel.json` checker's answer stays small however long a file's names are and however many keys it has: each list
  holds its first 200 notes and says when there are more, and the grade and the counts are still of every key. A deploy
  lists its first 49 warnings the same way.

### Apps on several servers

- The autoscaler counts what a production that runs a promoted preview uses as production's. It took it for the previews'
  own, so a server it kept busy looked idle, and its busiest app was never the one moved.
- `weft servers drain` finishes where a project's production runs a promoted preview, and production stays up while the
  two move: before, the drain stood still and production was not started again if it stopped (decision 0071).
- A promoted preview of a commit is built on the server production runs on, so production no longer answers 503 after
  promoting one. Promoting or going back in a project that never deployed production places it, so its background jobs
  are sent to it and its crons run. A preview deployed from a folder has no commit to build again: production placed for
  it goes on the server that built it, and where production already runs on another server, deploy the folder to
  production in place of promoting it (decision 0036).
- An app's release command runs once for each deployment. It had run again on every other server that built the
  deployment again, as after a rollback (decision 0036).
- A server that holds an app with no deployment that worked, or one that was taken down, can be drained; and an app
  that does not start on the server it moved to no longer holds up every move after it (decision 0071).
- One team's custom domains, moves and takedowns no longer slow another team's servers: what each server asks the
  control plane every few seconds reads its own team's alone (decision 0162).
- A production spread across servers no longer stops for a moment on the server that takes over when its home fails
  just as that server asks for its routes (decision 0178).
- A project taken down by mistake keeps its background jobs: they wait, with no attempt spent, and are delivered once it
  is restored (decision 0089).
- Making a busy production private, or having it taken down, frees the memory its other copies held on the team's
  servers, which kept new apps off them (decision 0178).
- With edge mode on, a cloud whose API hangs no longer delays the failover of teams in other clouds, which had waited for
  it. In its own cloud, each team's next edge server is chosen and announced at once, and gets the address when the API
  answers (decision 0086).

### Projects

- Deleting a project also removes the folders `weft deploy --folder` sent to the team's own bucket for it, which had stayed
  there for good. The answer now says what does stay in the bucket: its builds, caches and files (decision 0193).
- What a team names (a webhook, a bucket, a server, a production's own domain, a remote image) is reached only at an
  address IANA's registries leave to the public internet: every range they keep for something else is refused, written
  as IPv4 or inside IPv6. A webhook saved at such an address stays listed, and its deliveries say why they fail
  (decision 0111).
- One team's webhooks no longer wait for another's: each look sends every team's oldest first, 20 at once and up to 200
  in a look. A delivery one release cannot read holds up no other (decision 0236).
- A webhook is sent `deploy.failed` whichever way a deploy fails: also when its server goes quiet, its build passes the
  time limit, or it fails on a build server. It is sent `server.offline` also when the server's apps were started on
  another server. An event is queued once however often it is reported, under one `webhook-id`, so a receiver can tell a
  repeat.
- A receiver that answers 2xx is not sent the event again, however its answer ends.
- `weft webhooks test` is refused while 1,000 deliveries wait for that webhook. A webhook's address holds at most 2,048
  characters in its path and in its query, and no character a request cannot carry. A webhook added before
  with any other address stays, and is listed, changed and removed as before.
- Turning a webhook off stays, though someone changes its events or address at the same time.
- `server.hygiene_alert` is sent when a server first needs attention, as Server Hygiene & Patch Status says it, and again
  only after it was well. Until now it could be asked for and was never sent.
- `backup.completed` is no longer offered to webhooks, since nothing makes a backup yet. A webhook that asked for it stays
  as it is.
- `weft webhooks test` sends an event the webhook asked for, where it always sent `deploy.succeeded`.
- A project has a hundred custom domains at most, and their checks run a few at a time, so one project with a great
  many no longer slows every other team's. A project that already has more keeps them all; it adds another once it is
  under a hundred (decision 0098).
- Naming an alert address again, or removing it and naming it again, mails it another confirmation link every ten
  minutes at most and four times a day, and a team has twenty such links a day in all: past either, `weft alerts add`
  says when to try again and exits with 9. An address that refuses mail no longer holds up other teams' alerts
  (decision 0100).
- Where anyone may sign up, `WEFT_GITHUB_TOKEN` comments on the pull requests of the operator's own team alone; other
  teams' comments come from their own installation of the GitHub App. Branch names and what a build says are shown in
  the comment as plain text, never as links, images or mentions (decisions 0032 and 0092).
- When many servers go quiet at once, each team's failover and offline alert come as its own server is given up on
  rather than after every other silent server's turn, and an error about one server no longer ends the pass for the rest
  (decisions 0074 and 0177).
- Uptime checks are made 64 of a team's productions at a time, so one team's that do not answer keep no other team's
  from their minute. A team with more than some 320 productions down at once has each checked every other minute or so
  until they answer (decision 0055).
- One team's bucket or cloud account that does not answer no longer keeps other teams' stale uploads, edge addresses
  and autoscaling waiting (decision 0096).
- A bucket, a connected server, a git host or a certificate authority that sends without end, or never answers, no
  longer holds up the control plane, a server's agent or the CLI: every answer is read up to a most and by a deadline,
  and the call fails saying which. The limits to know of: a command of the CLI's ends after 30 minutes, a folder it
  uploads included; `weft blobs put` and `get` after 12 hours; `weft logs --whole` after 6 hours, or at 512 MB of one
  server's log. A bucket's listing ends after 100 pages or 30 seconds, and a cache a server keeps in it is waited on
  down to 32 KB a second, 30 minutes at most. A team has 8 calls to its bucket under way in the control plane at once,
  and a call past them waits 30 seconds for one to end (decision 0111).

### Agents and servers

- A server that goes back from an agent release keeps that release from its own team's servers
  alone: every other team's servers take it as before. The release stops for everyone only when the operator halts it,
  or when servers of two teams or more, and at least a quarter of the teams that took it, cannot run it; and never once
  every server has had an hour with it. `weft agents rollout` and the API say which teams it is held back from
  (`held_back`). A server that calls in and never takes the release holds a stage up for an hour at most.
- An agent release that was halted can be started again: have the control plane name the release before, then that one.
  Restarting the control plane alone still undoes no halt, and `weft agents halt` says both.
- A line with a NUL byte in it, or thousands of long lines at once, no longer stops every log of the server that printed
  it from being sent. A server sends its logs in smaller parts, remembers each as it is taken, and leaves out a part the
  control plane refuses, with a line in the project's logs that says so; the server's whole log still has it.
- What a server says is held to what is kept of it: an id, a reason or a warning past its length is cut, and a list past
  its length is read as far as it goes. A server's whole log still keeps every line whole.
- A server whose clock is wrong no longer wipes its project's metrics: what is kept is judged by the control plane's
  clock. A minute that has not come yet, or is more than a day old, is not kept, and a log line from the future is dated
  when it arrives. The server's agent dates what it sends by the control plane's clock, so its metrics and logs are kept
  under the right time all the same. The dashboard's logs page opens whatever time a line has.
- One of a team's servers can no longer take the place of another by saying it is at the same address: the server that has
  said the address longest is believed while it calls in, and its connections are told by its own key. A new server given
  a removed server's address takes its place once the old one has been quiet for a minute (decision 0167).
- A server cut off while it built, whose deploy another server then finished, no longer replaces that build with its own
  when it comes back: only the server a build ended under may report its end again.
- `weft logs` and every other command print what an app or a server said without letting it control your terminal: text,
  tabs and colours stay, a colour ends with its line, and codes that would move the cursor, clear the screen, change the
  window's title or set the clipboard are left out, in a file or a pipe too. `--json` still has them, escaped.
- A control plane that was stopped or cut off while a release was rolling out no longer takes its servers' silence for a
  bad release: servers that went back because nobody answered them are offered it again, and the rollout goes on.

## 0.1.11 (2026-12-22)

### Control plane

- One caller can no longer take the control plane's memory or connections from the rest: an upload is read a
  piece at a time, only once its deploy is known to be the caller's team's, and a connection that sends
  nothing is closed. An upload that keeps moving works as before, however long it takes.

### Deploys and previews

- A server's first preview has its screenshot, however long Chrome's image takes to fetch.
- A repository whose Dockerfile, `package.json` or other file Weft reads is a link out of it fails its deploy and names the
  file. It was taken for one that is not there, and a repository with such a Dockerfile served as a site (decision 0221).
- A deploy that runs only workers or crons has no website: its address answers as one with no app, and the CLI, the API
  (`no_site`) and the dashboard say it answers no visitors. To serve files beside a worker, name their folder in
  `outputDirectory`, `.` for the project's own (decision 0206). The same goes for a `platform.json` whose crons run a
  command and that names no process: its files were served to anyone. A site beside such a cron names its folder too.
- `./dist`, `/dist`, `dist/` and `src/../dist` are one output directory, as on Vercel. One outside the project (`../dist`)
  stops the deploy and says why (decision 0098).
- A build output whose `functions/` holds a link back to a folder above it fails its deploy with that reason, and holds
  up no other build (decision 0023).
- An image `url` over 3,072 characters answers 400, as in Next.js, and a `remotePatterns` host or path over 256 characters
  stops the deploy, as on Vercel. Patterns with several `**` are matched in one pass (decision 0026).
- A cron schedule with a very large step (`5/4294967295`) runs at the one minute it names, and at no other.
- A preview of a branch with a two-character name (`qa`, `v2`) gets HTTPS where each preview has a certificate of its
  own: its address is now `qa-<six characters>--<project>-<scope>`, and the one it had still answers (decision 0195).
- Crons run again as soon as a server's clock that was ahead is set right, and the project's logs say how far ahead it
  was; before, none ran until the time had passed the wrong one (decision 0012).
- A script slipped into one of the control plane's own pages never runs, and no browser or proxy keeps an answer that
  may hold a secret.
- `WEFT_SECRET_KEY` makes the same keys whether its letters are capitals or not. If yours was written in capitals, deploy
  each project that takes background jobs once more, its app holds a key made from them; and do not go back to the
  release before, which refuses the servers installed and the apps built since (decision 0176).
- What one team is waiting for, a cloud or Stripe, no longer holds up every other team. A request that cannot be served
  within ten seconds says that Weft is unavailable rather than hanging.
- A project has at most a hundred deploys and commands waiting or running. One more is refused and says so, and a push
  past it is skipped with an entry in the activity log (decision 0184).
- A server that asks for work many times at once costs the control plane no more than one that asks once.
- A preview's sign-in page and the report form answer as fast however many projects there are.
- `weft abuse takedown` and `weft abuse restore` take an app's address, or its team and name (`team_acme/shop`), or its
  id. A name alone is refused, with whose they are, once two teams have it (decision 0089).
- `weft abuse` shows what the first and the latest to report an app wrote and where to answer them, not the first alone.
- Deleting a project leaves none of its deployments, variables, domains or keys behind, and a new project of its name takes
  none of them; the control plane keeps its name and when it went, and the operator's reports of it. One the operator has
  taken down is deleted only once it is put back (decision 0193).

### Releases

- The Apple Silicon (`aarch64-apple-darwin`) `weft` CLI is added to a release with signed sums of its own,
  `SHA256SUMS.macos`, so no file a server fetches is ever replaced; until then `install.sh` on a Mac says that its build
  is on its way (decision 0216).
- Installing a release again over a server whose agent had just taken it by itself no longer waits 200 seconds and then
  restarts its router, which turned away the visitors of that moment. It met a self-hosted Weft being upgraded with
  `self-host.sh` where packages took a while to fetch, as on a first upgrade on Ubuntu 24.04 (decision 0175).

### Teams and sign-in

- A member is their GitHub account, not the login they were added by. Whoever takes a login somebody gave up is no
  longer let in as them, and a member who renames their account stays on their teams, listed under the new login, with
  their tokens. `user:<login>` in a project's access policy is the first account that opens the project under it.
- On a control plane open to sign-up, someone removed from a team they started no longer comes back onto it as they next
  sign in: they start another. The last member of a team started that way cannot be removed, nor can two members who
  remove each other at the same moment leave it with nobody.
- The page that signs the CLI in, and every other that acts for a signed-in browser, takes only what this control plane's
  own pages send.
- Removing a member forgets the tokens they made, for good: adding the same login again brings none of them back.
- Signing in, to the dashboard or to a preview, never leads on to another site, whatever a link holds as the page to go
  back to.
- What someone on no team does is no longer counted, nor their referral credited, as the operator's own team's.
- On a control plane open to sign-up, adding someone to your team asks them first: they say yes, or start a team of their
  own, on a page that says who asked and who is on the team, as they sign in or at `/v1/auth/join`. `weft members add`
  prints where, `weft members list` says who has not answered, and `weft whoami` names the team you act for. Where only
  members let people in, someone added is on the team at once, as before.
- A preview is told only the organisations and teams its project's access policy names, no longer every one its visitor is
  in. When a policy comes to name another, whoever it keeps out is sent through sign-in once more, which finds out.
- A control plane on HTTPS signs nobody in to a preview served over plain HTTP, except on `localhost`. Set
  `WEFT_ROUTER_SCHEME=https` on a router behind something that does TLS for it; until then its visitors are asked to go on
  over HTTPS as they sign in.
- The activity log says when someone joins a team that asked them, and when an installation of the GitHub App is
  connected.
- `weft login` no longer leaves a working token in your browser's history. The browser takes back a code that works
  once, for a minute, and only for the `weft login` that asked, and the token goes straight to the CLI. Update `weft`
  to have it: an older one still signs in, the old way, for one more release (decision 0013).

### Marketplace

- What linking a service does to a project is settled before the first can be provisioned (decision 0214): a link never
  takes the place of a variable the project has, and says what to do instead; it reaches production alone unless told
  otherwise, as a preview would share production's data; unlinking and deleting take away only what the service itself
  wrote; and each deploys again what it changed, or says what it would change with `--dry-run`.

### Dashboard

- The Feedback dialog takes the keyboard as it opens and gives it back as it closes.
- Long webhook URLs wrap inside the one-time secret panel and Remove/Rotate confirm dialogs on a phone, with
  no sideways scroll.

### Docs

- The [threat model](docs/threat-model.md) names the tests that try each attack it lists. Eight of its rows named one
  that tried something near it, and now name one that tries the attack itself: a preview's build given a variable
  production alone has, a cloud account's token copied to another team, and a preview's cookies and bypass token
  reaching the app are the three nothing had tried.

### CLI

- `weft login` finishes when the browser comes back, though it, or another program on the machine, holds another
  connection open to it.

### Platform

- One function's mistake no longer stops a project's others: a function that answers after its time limit, or leaves a
  failed promise behind, fails alone and is named in the logs. After an exception nobody caught, requests under way get
  their answers before the functions start again. From each project's next deploy (decision 0067).
- An upload that does not arrive whole is that request's failure alone, for an app served by Bun with functions in `api/`
  beside it too. From each project's next deploy (decision 0136).
- A function's streamed answer is made as its visitor takes it, so a slow phone no longer fills the project's memory. When
  they leave, one that answers with a `Response` still goes on to its end, but no longer for ever: an event stream nobody
  reads is stopped at the function's `maxDuration`, or after 5 minutes where it has none. `"supportsCancellation": true` in vercel.json's `functions`, as on
  Vercel, stops it as they leave. `request.signal` aborts then. From each project's next deploy (decision 0023).
- A page whose function fails half way through is cut off, and never kept: before, it ended like a whole one, so the router
  could answer every visitor with half a prerendered page. From each project's next deploy (decision 0148).
- `request.url` always names your app's own host, whatever path a visitor sends, so a link or an origin check made from it
  is your app's. From each project's next deploy (decision 0023).
- A function given to Bun beside others on Node cuts its answer off when its Bun stops half way, where the visitor waited
  for the rest for ever. From each project's next deploy (decision 0159).
- What visitors send your functions no longer fills the memory they all share: the bodies being read may hold a quarter of
  it between them. **A function that reads a body of more than 112 MB whole, or 56 in a preview, now needs its project to
  say so**: in `platform.json`, `"functions": { "api/upload.ts": { "maxBodySize": 200 } }`, in MB. A larger one is answered
  413, and one that comes while others hold the room 503, with a word to try again; small requests still get through, and
  one whose end is a long time coming gives way to those that need its room (408). A body taken as a stream is not
  counted, and `maxBodySize` may also raise Vercel's 4.5 MB for a function with its helpers. From each project's next
  deploy (decision 0233).
- A visitor answered early by a function on Bun beside others on Node, while still sending, reads that answer: now and then
  they got a 502 in its place. From each project's next deploy (decision 0159).
- A deploy that asks for something its server's agent is too old to know (a Dockerfile path before 0.1.2, a worker-only
  project before 0.1.9) fails and says to update the server, where it left that out and could serve the source as files.
- `weft servers list` and `weft agents rollout` say when a server's router runs another release than its agent: a router
  that could not move to a new release served on by the old one, and the server read as updated.
- A server whose agent is older than its control plane no longer goes offline for good over a routing table it
  cannot read: its apps serve on as they were, and it is still told of the release that reads it and moves to it
  by itself. One new word in the table costs the app it is about, and never every app on the server.
- An MCP client that asks before a tool runs now asks before every one that lets somebody in, hands a secret
  out or cannot be taken back: each tool says what it does (decision 0161). A token an MCP client was given
  names that client in the token list and the activity log, so it can be revoked alone.
- `mcp.weft.sh` answers MCP and nothing else of the control plane.
- The activity log says when someone signs in with `weft login` or lets an MCP client in.
- Answers that hold logs, commit messages or reports tell an agent that those words are data.
- A server's **Server Hygiene & Patch Status** reads `ok` only when its security updates, automatic upgrades, SSH passwords and firewall are all known and good; one with
  nothing wrong and one of those not known reads `unknown` and says which. SSH is read as sshd reads its config,
  upgrades as apt does, and update counts only while apt's own lists are fresh. You own your server's security — these
  checks are informational, not 0-day protection, EDR, or managed security (decision 0212).
- `weft-router` looks a custom domain's name up before each HTTP-01 order, again every 20 seconds, and asks at once when it leads to this server, to the team's edge or to a server that passes
  the challenge on here; a name that plainly leads elsewhere is asked for once an hour until then. Where DNS cannot
  tell (a server behind NAT, a name at Cloudflare) it asks at once, then at most four times an hour, and a certificate
  in force is renewed whatever DNS says, so a server behind NAT, a load balancer or a proxy keeps its certificates.
  `weft servers diagnose` (and `--json`) and project domain status show each host's TLS/ACME standing (waiting on
  DNS, refused with the last ACME error, expired, or active with why its renewal waits), so a `rateLimited` or "pointing
  elsewhere" failure is visible without reading the router's stderr (decision 0210).
- A domain that points elsewhere keeps saying where it points, and only the servers that run a project's app are believed
  about its domains' certificates (decision 0210).
- A certificate the server's full disk cannot take is served from memory and written once there is room, with no new
  order, and a previews wildcard near its end no longer has every preview asked for every ten seconds; Let's Encrypt's
  limits used to be spent on both (decision 0210).
- A name whose DNS servers never answer no longer holds up the certificates of a server's other names (decision 0210).
- A server behind NAT keeps the public address you gave it: installing Weft on it again keeps `WEFT_PUBLIC_ADDRESS` in
  `/etc/weft/agent.env`, and `self-host.sh` hands its server's agent the `WEFT_ADDRESS` you set (decision 0050).
- The certificate of a custom domain or preview that is gone, and its private key, leave the server once the
  certificate has run out; until then a domain brought back is served at once (decision 0212).
- An agent on the operator's `WEFT_AGENT_TOKEN` that names another team's server is refused what it reports for it, as
  its claims already were (decision 0212).
- What a server said of itself goes with it when it is removed: no patch status or certificate standing is shown for a
  removed server, and what earlier removals left is deleted (decision 0212).
- `weft servers destroy` never loses a server you pay for: where your cloud has not said yet whether it made the server,
  it says so and to try again in up to ten minutes, and then finds the server and removes it; one still booting goes at
  once, and no app is placed on it as it does; one your cloud does not show while its agent still
  calls in is refused, with what to do; and one your cloud no longer has is refused while an app is still placed on it,
  as any other is (decision 0038).
- The agent copies a build for `weft run` and cron commands, and packs it for the team's bucket, through no link in it,
  each file as it was when it was opened: an app writing to its folder meanwhile no longer leaves the kept build
  unreadable. A build whose app holds a socket is kept now, without it, and a file with holes as what it stores. A
  build of folders thousands deep is removed like any other (decision 0221).
- `weft deploy --folder`: what an archive may say of one file (its name, where its link leads) is held to 8 MB, which no
  folder the CLI packs comes near.
- A project's root directory, output directory or Dockerfile that is a link out of the repository fails its deploy and
  says so. A link that stays in the repository is followed as before.
- A deploy file (`vercel.json`, `package.json`, a lockfile, `.vercel/output/config.json`) larger than 32 MB fails the
  deploy with its name.
- `weft dev` reads its folder on macOS, where it found no `package.json` or `vercel.json` in any.
- A Dockerfile app whose image has a link for `/etc` gets its `hosts`, `hostname` and `resolv.conf` where the link leads
  in the image. One whose link leads out of it does not start, and says why.
- Weft's own name server answers a malformed query with no more than was sent, and one host holds at most eight of its
  TCP connections, a minute each, so that there is always room for others (decision 0050).
- A name Weft publishes in an operator's DigitalOcean domain is never left behind, pointing at a server that is gone,
  when a change is cut off half way. The operator's token needs **domain:delete** besides `domain:read` and
  `domain:create`, or no name moves or goes (decision 0195).
- The control plane stops, to be started again, when its name server or what tells it of other control planes' changes
  has ended, where it went on and said it was well (decisions 0043 and 0050).
- One busy team no longer holds up everyone's names: the operator's Cloudflare, Route 53 or DigitalOcean is asked for
  the names Weft holds only when one of them would change, with calls to spare, and what is taken down goes first
  (decision 0050).
- A server that goes offline and a production that goes down are told to the team, in its activity log and by mail,
  though the control plane or its database failed at that moment (decisions 0055 and 0074).
- An app the reputation check takes down, and one the operator puts back, are told to the team the same way
  (decision 0089).
- A build that ran out of tries is always shown as failed, and a finished production build always goes live, though the
  control plane or its database failed at that moment; builds left "Building" for ever by it before are ended too
  (decision 0040).
- The control plane's memory no longer grows with every custom domain anyone ever checked.
- The activity log no longer says that something was deleted, removed or revoked when there was nothing there to begin
  with: that line now ends "(nothing there, not done)", as a dry run's says it was one (decision 0190).
- A token held to one project's previews reaches that and no more however its request is written: a request
  with a field its operation does not take, one said twice or one in the wrong place is refused, and says
  which (decision 0030). Limits on exports and feedback count each caller apart.
- An `Idempotency-Key` stands for the whole request, its team and its query included, so a dry run's answer
  is never given to the real request, and a rollback tried again with its key moves production once
  (decision 0031).
- `weft env set` with no value changes only the environments it names, each keeping its own value; `--only`
  takes the variable out of the others.
- An app reads its visitor's address in `x-real-ip` and `x-vercel-forwarded-for` as well as `x-forwarded-for`, and none
  of them can be made up by the visitor. Headers only a platform or a proxy would say (`x-vercel-ip-country`,
  `x-middleware-subrequest`, `forwarded`, `cf-connecting-ip` from anyone but Cloudflare) no longer reach an app from a
  visitor. If a proxy of yours in front of Weft sends its own `x-forwarded-*` headers, name it in
  `WEFT_TRUSTED_PROXIES`, or your app stops seeing them.
- A branch's routes and middleware never see a preview's bypass token, a share link or a visitor's sign-in, so a
  `vercel.json` cannot send one elsewhere. In a build that leaves `.vercel/output`, `x-weft-identity` goes to its
  functions and no longer to its middleware, nor to a prerendered page unless its `allowHeader` lists it. If
  somebody you do not trust could push a branch, replace the bypass tokens used on its previews.
- A request that names no host, two, or something that is not one is refused with a 400, and a connection switches to a
  WebSocket and to no other protocol.
- A visitor with a cookie holding a letter outside ASCII is no longer sent to sign in again and again, and their app is
  sent its cookies.
- While an app moves between servers its crons run on one of the two, not on both; and on an edge server that is home
  to an app spread across several, none of its cron or job calls is lost to another server.
- A day of a project's metrics takes at most 64 MB of a server's disk, whatever a visitor sends as a request's method.
- Installing Weft on a server does nothing as root in the folder the agent's own user keeps its releases in: that user
  lays each release out itself. A link there that leads out of the folder stops an install with "Permission denied"
  (decision 0069).
- On a server that runs both a control plane and an agent, the control plane's settings and keys in `/etc/weft` stay
  with the control plane's own group. Uninstalling the agent there leaves those files as they are (decision 0205).
- `self-host.sh` and `install.sh` check that Weft signed the release they download, and install nothing when it did
  not. Where no `openssl` can check it, as on macOS without Homebrew's `openssl@3`, `install.sh` says so and goes by
  the release's sums. For builds of your own, set `WEFT_RELEASE_PUBLIC_KEY` to your key (decision 0189).
- A control plane built without Weft's release key says so as it starts, and warns with each server it installs that
  the release's signature was not checked (decision 0189).

## 0.1.10 (2026-12-21)

### Releases

- A tagged release publishes signed Linux agent, router, control-plane and CLI binaries as soon as those builds
  finish — it no longer waits on macOS runners — so live servers can auto-upgrade without a `macos-latest` queue
  stall (decision 0216; run 50930661479). The Apple Silicon (`aarch64-apple-darwin`) `weft` CLI attaches afterward
  with the same `SHA256SUMS` re-signed and every Linux digest unchanged; Intel Mac CLI builds are not shipped.

### Marketplace

- Browse the curated **Marketplace** catalog (Available and Coming Soon) in the dashboard, CLI, and MCP:
  Self-Hosted Neon (Postgres 16) is listed as **Coming soon** until your servers can run it and back it up;
  this release ships the catalog, and the API, CLI, MCP tools and dashboard page it will be used through. Coming
  Soon entries (auth, cache, object storage, billing, **Svix** for webhooks, analytics, errors/uptime, search,
  jobs, realtime utilities, and self-hosted Actions runners) are listed for the roadmap and cannot be provisioned
  yet (decision 0214).
- Public SEO landing page at **weft.sh/marketplace**: every catalog app rendered from the same domain
  catalog (held JSON, drift-checked in CI), with search, category filter, and deploy CTAs.

### Dashboard

- Buttons look like buttons again: since 21 December each one was plain text, with no colour or edge, and the
  checkboxes and radio buttons could not be seen, ticked or not. Nothing they did had changed.
- An AI agent in the browser is told which of the dashboard's buttons are a person's: giving access,
  choosing the code that runs, spending money, removing something and changing production. It still deploys
  previews and sets variables (decision 0042).
- A link to the dashboard can no longer write a notice in Weft's name, and a very long line in a build's log
  no longer stops its page.

### Docs

- weft.sh has a **Server Hygiene & Patch Status** page at `/server-hygiene`: the seven read-only, file-only
  host probes (updates, unattended-upgrades, reboot-required, SSH, firewall, TLS expiry, Weft version drift),
  where they surface (dashboard, CLI, MCP via `servers.list`), and a clear boundary that you own your
  server's security — not 0-day protection, EDR, or managed security.

### Marketing site

- Marketing pages never show raw Markdown backticks in prose: content strings and the site-wide guardrails
  refuse `` `inline code` `` left in copy (use real `<code>` instead).
- New `/starter` page for the Weft Nx monorepo starter (`Weftsh/weft-starter`): three apps (Vite + React web on
  nginx ports 80/8080, Hono API, BullMQ `worker_only`), seven bounded packages, architecture gates, Marketplace
  env vars, a `weft login` / `projects create` / `deploy` quick start, and the pre-wired GitHub Actions → Weft
  deploy workflow. Linked from the nav, footer, docs, move-from-vercel and `llms.txt`. The starter is
  MIT-licensed; Weft Deploy remains open-code / source-available under FSL-1.1-ALv2.
- VPS sizing calculator at `/tools/vps-size`: framework, productions, previews, bandwidth and managed DB →
  recommended DigitalOcean droplet, Weft hosted cost, and a downloadable stack card. Keyless
  `POST /api/tools/vps-size` (decision 0211).
- What you type into weft.sh's tools never goes with an analytics event: the domain checker keeps a domain
  in its address's fragment, which analytics leaves out, and a link shared before still opens the domain it
  names (decision 0211).
- The guide and the agent skill have a browser trade a preview's bypass token for that preview's cookie, in
  one request to the preview alone. The header they advised went to every host the page loaded from
  (decision 0009).
- Custom-domain / SSL / CAA readiness at `/tools/domain-check`: the DNS and CAA records Weft expects, as advice
  only — never probes your host. Keyless `POST /api/tools/domain-check` (decision 0211).
- Next.js standalone Dockerfile generator at `/tools/nextjs-dockerfile`: multi-stage Dockerfile plus
  `next.config` snippet. Keyless `POST /api/tools/nextjs-dockerfile` (decision 0211).
- Deployed with Weft badge at `/badge.svg` and `/tools/badge` (Markdown and HTML copy helpers).
- `/llms.txt` documents every keyless tool API; PostHog events tag `source: agent-api | web-widget` and
  `user_agent`.

### Platform

- A cloud account with more servers than one page of its provider's list holds is read whole. A server on a
  later page was taken for one never made, so Weft made another in its place while its owner went on paying
  for both.
- Keyless MCP (`/v1/mcp/keyless`) surfaces `/api/tools/*` validation and rate-limit errors as
  `(invalid_input)` / `(rate_limited)` with field details, not a generic `(internal)` fallback.
- **`mcp.weft.sh` MCP server** (decision 0213): Streamable HTTP at `/v1/mcp` (OAuth 2.1 / bearer; 401 on connect)
  with MCP tool annotations, plus **keyless tools** at `/v1/mcp/keyless` (Vercel savings, `vercel.json` check,
  VPS sizing, Next.js Dockerfile, domain readiness)—rate-limited and tagged `source: mcp-keyless` in PostHog.
  Set `WEFT_MCP_URL=https://mcp.weft.sh` for Host-aware OAuth metadata; Caddy terminates TLS for `mcp.weft.sh`.
  Discovery at `/.well-known/mcp.json`. Directory submission pack: `docs/mcp-directory-submissions.md`.
- Each server's **Server Hygiene & Patch Status** is reported by its agent (pending Ubuntu security updates,
  `unattended-upgrades`, reboot-required, SSH password auth, firewall, TLS cert expiry, and agent/runtime
  version drift) and shown on `weft servers list`, diagnose, MCP, and the dashboard server row. You own your
  server's security — these checks are informational, not 0-day protection, EDR, or managed security
  (decision 0212).
- Custom domains no longer burn Let's Encrypt's failed-validation quota while DNS still points at another host
  (for example Coolify during a zero-downtime cutover). `weft-router` waits until the name resolves to this
  server or edge address before any HTTP-01 order, retries that check every 20 seconds with the observed vs
  expected addresses recorded, and as soon as DNS flips fires the first ACME order cleanly.
  `weft servers diagnose` (and `--json`) and project domain status show each host's TLS/ACME standing —
  waiting on DNS, refused with the last ACME error, or active — so a `rateLimited` or "pointing elsewhere"
  failure is visible without reading the router's stderr (decision 0210).
- CI's rust leg no longer flake-timeouts a full-workspace run that already finished every gate: the gates-step
  budget is eighteen minutes when crate tests run (fourteen otherwise), the `rust` job has twenty-five minutes so
  checkout/toolchain/caches keep headroom, and `cargo xtask check` holds both floors (decision 0208; run
  50892613474).
- A repository that commits a link where Weft reads or writes a build's files reaches nothing outside its
  own build: the router serves a folder only from inside the build it belongs to, and an image is exported
  to a folder of the agent's own first.
- A Build Output API build that keeps prerender fallbacks under `functions/` but leaves no `static/`
  directory on disk still answers those fallbacks on the first visit. The link fix had looked for
  `functions/` through `static/`, which every such deploy names but a build may omit on disk.
- CI, Heavy suites, Release and Deploy wall clock are cut without dropping gates or signing: CI runs rust,
  marketing-site and dashboard legs side by side with a required `gates` aggregator; Heavy suites build release
  binaries once and share them with conformance/load/cost; Deploy builds the dashboard, site and musl control
  plane together; Linux jobs honour `WEFT_LINUX_RUNNER` for larger runners (decision 0208). Weft remains
  open-code / source-available under FSL-1.1-ALv2.
- A team can name HTTPS endpoints that receive Standard Webhooks when a deploy starts, succeeds or fails,
  or when a server goes offline: `weft webhooks create --url https://… --event deploy.succeeded`. The
  signing secret is shown once, at create and when it is rotated (`weft webhooks rotate`). A private or
  local address is refused. `weft webhooks test` queues a delivery, and `weft webhooks deliveries` lists
  what was sent. The Team page's Webhooks tab does the same: the secret is shown once when an endpoint is
  added or its secret is rotated, and the list afterwards has no secret (decision 0209).

## 0.1.9 (2026-12-21)

### Platform

- Dockerfile projects can run as a **worker only**: turn on `worker_only` in Project Settings, with
  `weft projects update --worker-only on|off`, or `projects.update`. The next Dockerfile deploy is one
  `worker` process that does not listen on `PORT` (BullMQ, Sidekiq, Celery, cron loops); the agent no longer
  waits sixty seconds for a port that never opens. Uptime probes skip the project while the setting is on.
  Default stays off (a Dockerfile is still a web process). Applies from the next deploy (decision 0206).
- Agent/runtime upgrades no longer orphan live apps when pasta is upgraded for TCP keep-alives. Installing a
  newer pasta package never runs `pkill` under running containers; each container whose pasta still maps the
  replaced binary is restarted cleanly through the runtime. The agent waits for pasta / `weft-runtime` instead
  of silently falling back to plain host processes when containers already exist, and `ProcessRuntime` refuses
  Dockerfile/OCI image apps so an image `ENTRYPOINT` (e.g. `docker-entrypoint.sh`) can never run as `sh -c` on
  the host. A `cargo xtask` static gate refuses any new bare pasta process kill in production code
  (decision 0207).
- `weft-uninstall` on a host that also runs the control plane no longer removes the `weft` user/group or
  runs `chgrp root /etc/weft`. It leaves control-plane secrets in place and heals the **whole** `/etc/weft`
  tree to `root:weft` (directories `0750`, files never world-readable, without loosening owner-only secrets),
  so a later control-plane restart (or deploy rollback) can still read `WEFT_GITHUB_APP_KEY` and the rest.
  Deploy heals that tree before restarting `weft-control-plane` and **fails loud** if ownership/mode drifted
  (decision 0205).

## 0.1.8 (2026-12-21)

### Referrals

- Personal referral short links (`https://weft.sh/r/<code>`) redirect through weft.sh's Caddyfile
  (`redir * /?ref=<code> 302`), not a Netlify `_redirects` file that production never reads. A deploy smoke
  check refuses a missing or non-302 `/r/` redirect.

### Platform

- Projects can turn **auto-deploy** off: GitHub pushes no longer create deployments (including production), while
  Deploy a branch / `weft deploy` / a specific commit still build. Default stays on for new and existing projects.
  Toggle it in Project Settings, with `weft projects update --auto-deploy on|off`, or `projects.update`. When off,
  the project header shows "Auto-deploy off" and the Deployments tab shows "Manual deploys" beside the Deploy
  action. (decision 0203)
- Dockerfile builds no longer fail with `EMFILE: too many open files` during `npm install` (and similar): every
  `buildah build` gets `--ulimit nofile` raised to 65,536 (or the agent's hard limit, if lower), new installs
  set `LimitNOFILE=65536` on `weft-agent` and `weft-runtime`, and a normal agent/runtime release upgrade raises
  the process soft limit with `setrlimit` and (as root) writes a systemd `LimitNOFILE` drop-in — no reinstall
  required for already-provisioned servers (decision 0204).
- Idle TCP connections from an app (Redis/Valkey with `keepAlive`, Node `setKeepAlive`, Postgres with
  `SO_KEEPALIVE`, and the like) no longer drop with `ETIMEDOUT` about ten seconds after the first keep-alive
  probe on Ubuntu 24.04. New installs and agent rollouts that restart `weft-runtime` install Ubuntu 26.04's
  pasta (which acknowledges the probes). Live pasta is not mass-killed; each app whose binary was replaced is
  restarted cleanly so the fix applies without a hand
  reinstall; `weft servers install` still does the same for servers that cannot self-update.
- DigitalOcean droplets Weft makes carry a per-team tag `weft-team-<slug>` beside the existing `weft` tag, so
  Managed Postgres, Redis/Valkey and Cloud Firewall trusted sources can trust the team's servers as Weft scales
  them up and down. The Servers page and `clouds.list` show both tags for a connected DigitalOcean account, with
  Copy buttons on the dashboard (decision 0201).

### Dashboard

- Project Variables: Edit pre-fills name and scopes (empty value keeps the sealed secret); Copy from project
  previews names only on the same team; Export encrypted `.env` emails ciphertext and shows the one-time key
  once in the browser. Values are never revealed or copied as plaintext in the dashboard (decision 0200).

## 0.1.7 (2026-12-21)

### Referrals

- Every member gets a personal referral link (`https://weft.sh/r/<code>`, also `/?ref=<code>`). Share it from the
  Team → Referrals tab (where the control plane bills): copy the link, see how many people signed up, how many
  paid, and how many free months you have earned. When someone new signs up with your code and their first Stripe
  invoice pays more than $0, you get one free month as a credit on your next invoice. Signing up with your own
  code, an unknown code, or a $0 invoice does nothing; card collection is unchanged.

### Platform

- Dockerfile builds no longer put Weft's `.weft-image` folder inside the Docker/Buildah build context: a
  `COPY . .` (and prettier, eslint, tsc, or any whole-tree check after it) no longer sees Weft's own export
  files and fails. The image filesystem is staged beside the checkout and moved into place only after the
  build, for both git clones and folder-upload deploys.
- The router looks up a custom domain in DNS before opening an ACME HTTP-01 order: while the name has no
  A/AAAA it waits and re-checks every 20 seconds without talking to Let's Encrypt, so pasting DNS records no
  longer burns the five failed validations per hour. Once DNS resolves it asks at once; real ACME refusals
  still back off from 30 seconds up to an hour as before.
- Production deploys pack, validate and reload weft-sh's real Caddyfile (nginx-SNI ports 4080/4443,
  `bind 127.0.0.1`, `/api/tools/*` → control plane). A failed live check restores the previous Caddyfile and
  the deployed commit marker, so rolled-back deploys no longer leave a stale SHA or a missing tools proxy.

### Alerts

- Production uptime mail waits for a configurable downtime delay (team default five minutes; per-project override)
  before a `production is down` email, and can pause during deploys and promotions (default on). Recovery mail is
  sent only after a down mail for that outage was actually sent — never an orphan `back up`. Projects can mute
  uptime mail or turn off recovery alone. A team is capped at ten alert mails in fifteen minutes, with one digest
  when further mail is held. Configure team defaults with `weft alerts settings` / `weft alerts settings set`, and
  per-project overrides with `weft projects update` (or the dashboard Alerts and Settings tabs).

### Marketing site

- The vercel.json checker's empty-column placeholders are italic again (scoped CSS now reaches the JS-built
  `li.empty` nodes, same root cause as the calculator breakdown gap).
- The Vercel → Weft calculator breakdown lines keep a clear gap between each label and its dollar amount on
  desktop and phone (Astro scoped styles now reach the JS-built list items).
- Vercel bill → Weft savings calculator at `/tools/vercel-calculator`: live side-by-side estimate, shareable URL
  state, and a downloadable PNG receipt. Action buttons use Weft's editorial styles (ink primary for the receipt,
  warm-border secondary for the share link) with intrinsic side-by-side sizing instead of browser-default gray.
  Linked from Tools in the nav/footer and quietly from Pricing.
- Keyless JSON API `POST /api/tools/vercel-savings` on weft.sh (Caddy → weft-control-plane): deterministic Vercel
  Pro vs Weft + DigitalOcean breakdown, CORS-friendly, IP rate-limited, with schema hints on 400. Agents discover
  it from `/llms.txt`.
- vercel.json compatibility checker at `/tools/vercel-json-check`: paste or load sample presets, see supported /
  mapped / warned / unsupported keys with a shareable grade, linked from the Tools index.
- Keyless JSON API `POST /api/tools/vercel-json-check` on weft.sh (Caddy → weft-control-plane): classifies a
  `vercel.json` with Weft's real Rust parser (`weft-adapter-config-vercel`), CORS-friendly and IP rate-limited;
  anonymized PostHog demand events record only unsupported key paths. Documented in `/llms.txt` beside
  vercel-savings.
- Shared button UA reset and editorial `.btn*` / `.cta` / `.button-quiet` classes, plus a Playwright guardrail
  that fails CI if any visible `<button>` still shows the browser's default gray face, if a page XHR/fetch
  answers 4xx/5xx, if the console errors, or if a page scrolls sideways at 375–1280px (WEF-84).

### Dashboard

- Each deployment on the Deployments tab shows its commit subject beside the short SHA when known (from a GitHub
  push's `head_commit.message`, or what the build server reported once it fetched the commit). When the commit has
  a body beyond the subject, a Weft-styled control opens and closes that description inline. Older deployments
  without a message render as before. The deployments API answers with optional `commit_title` and `commit_body`.
- The New project GitHub repository picker rows are full-width left-aligned list lines again (WEF-83): `owner/name`
  flush left with ellipsis when narrow, private/branch badges flush right, dividers between rows, and hover /
  focus-visible / selected states on the warm cream surface. Button's `justify-center` is overridden on every
  breakpoint so rows cannot sit centred in the listbox. A browser scenario holds path/badge edges within 24px of
  the listbox at 375, 390, 414, 768 and 1280px with no sideways scroll.
- Idempotent dashboard `GET` reads briefly retry (up to three tries over about a second) on a dropped connection or
  502/503/504, so a control-plane deploy blip recovers without flashing a "can't connect" banner; mutations are never
  retried that way. Browser errors that cannot reach `/v1/client-errors` while offline wait in a bounded in-memory
  queue and flush once a later API call succeeds or the browser comes online again, without re-queueing forever.
- The same Playwright UI/API/visual guardrails as weft.sh (shared `@weft/guardrails`): no UA-default buttons, no
  unexpected 4xx/5xx fetches, no console/`pageerror`, no sideways scroll at five widths, and list/picker rows
  stay left-aligned (WEF-84).

### Projects

- A project can turn off branch preview deployments (`branch_previews_enabled`, default on):
  `weft projects update <project> --branch-previews off` (or the Settings toggle). With it off, GitHub
  pushes and pull-request events to non-production branches create no preview build and record a skip in
  the activity log; pushes to the production branch still deploy as usual.

## 0.1.6 (2026-12-21)

### Errors

- PostHog Error Tracking accepts control-plane `$exception` events again: every `platform: "custom"` stack frame
  now carries the required `lang` (`rust` for panics and 5xx, `javascript` for dashboard `/v1/client-errors`
  reports), so Cymbal no longer rejects them with `missing field lang`. A 5xx on a matched internal `/v1/...`
  route (for example `/v1/agent/routes` or `/v1/agent/jobs/{id}/renew`) keeps Axum's route template instead of
  collapsing to `/v1/*`, still without path parameter values or query strings.

### Builds

- The agent's default `WEFT_BUILD_TIMEOUT_SECONDS` is 60 minutes, taken from `BuildPolicy::default().attempt_budget()`,
  so a long Dockerfile/Buildah build is no longer stopped at 15 minutes while the control plane still holds a
  60-minute lease. An agent config test holds the default equal to that budget and that an explicit override
  (and a non-number) still work.
- A build may run for about 60 minutes under its lease: the agent renews every third of the 30s lease (every 10s),
  and the default renewals cap is 360 so that cadence is an hour of wall-clock, not the previous 10 minutes that
  made long Dockerfile and C++ builds look like a dead server. When a job does use its renewals, it fails as
  "the job ran longer than its time limit" instead of "the server stopped responding", and the agent keeps
  calling renew after the lease is lost so each call still heartbeats the server while a doomed build finishes.
  Domain, application, control-plane and agent tests hold the budget math, the clear timeout, the heartbeat after
  Conflict, and the continued renewals.

### Alerts

- Alert emails are less noisy (decision 0196): a server offline is still marked in the activity log after a minute,
  but the mail waits four minutes of sustained quiet (and is withdrawn, with no recovery mail, if the server comes
  back sooner); offline and a lost edge standby are one incident mail; a planned `weft-agent` upgrade holds offline
  and edge-standby mails for three minutes; a server that flaps is not re-mailed for twenty minutes after a
  connection incident; and a first production's TLS/certificate failures wait three minutes for ACME before a
  production-down mail. Domain, application and feature tests hold each case with an injectable clock.

### Dashboard

- The searchable repository picker on New project left-aligns each row and puts the repository name on its own line above the owner and badges, so long shared prefixes (as on live `admin-remix/mes-admin`, `mes-backend`, `mes-qwik-lander`) stay distinguishable at 375px instead of truncating to the same `owner/mes-…` string. A browser scenario holds left alignment at 1280, full name visibility at 375, and no sideways scroll at both widths.
- New-user onboarding (phase 1): the signed-out screen states the promise ("Your app, live on your own servers. First deploy in about 5 minutes."), offers Continue with GitHub plus Already use Weft? Sign in, and shows a calm four-stage first-deploy preview beside it. A new team with no server or no project sees a Get your first app live checklist on Projects (Add a server → Connect GitHub & pick a repo → Deploy → Live) driven by real state, with Skip for now remembered per person; once live, a dismissible Worth doing next list appears. The new-project form shows a searchable repository list (private/public and default branch when known), prefills the project name from the repo, and previews the future free host. The first deployment opens build output by itself, and production URLs offer Copy URL and Open. Browser tests hold sign-in, checklist progression, the repo picker, first-deploy and live URL at 375px and 1280px in light and dark with no sideways scroll.

## 0.1.5 (2026-12-20)

### Builds

- A Dockerfile build on a real Weft server (`User=weft`) no longer falls through to bare `nice` and starves the
  agent's heartbeats: `buildah` is capped in a sibling cgroup of the agent's own delegated cgroup
  (`DelegateSubgroup=agent`) with `cpu.max`, `cpu.weight=20` and `memory.high`, and the agent's subgroup
  `cpu.weight` is raised to 500 even when the installed unit file predates those settings. `systemd-run --scope`
  stays as a secondary path; `nice -n 10` is last resort only, and each build logs which mechanism applied so a
  silent fallback cannot hide. Domain and buildah tests hold the preference order, the cgroup writes, cleanup, and
  a CPU-burner proof with systemd-run forced off (decision 0194).

### Dashboard

- The Live Run Timeline on a deployment row is a single flush hairline surface (no nested card), finished rows open with one disclosure straight into the four steps (no nested Details toggle), the timeline no longer repeats a `production` chip the row header already shows, Roll back / Promote sit top-aligned with the row header, and finished runs freeze elapsed at `finished_at` (or omit the timer when a historical deploy has no completion time) instead of counting up from `Date.now()`. Unit and browser tests hold it at phone and desktop widths in light and dark.

### Projects and domains

- Customer apps get free hosts on a domain of their own (`WEFT_PLATFORM_DOMAIN` / `WEFT_PREVIEWS_DOMAIN`, `weft.cx` and `preview.weft.cx` on the hosted control plane), never under `weft.sh`: production is `https://<project>-<scope>.<platform domain>` and a preview `https://<branch>--<project>-<scope>.<previews domain>`, with `<scope>` eight characters from the project id so two teams' projects of the same name never share a host (decision 0195). A project's name is unique in its team alone. Where the control plane publishes Weft's names, DigitalOcean Domains is a fourth place beside the built-in name server, Cloudflare and Route 53 (`WEFT_DIGITALOCEAN_DNS_TOKEN`, optional `WEFT_DIGITALOCEAN_DNS_API_URL`): A/AAAA records stay pointed at each app's server or the team's edge address, including when a project moves or edge mode toggles, and go when the project does, so ACME HTTPS works on first deploy. A verified custom domain still wins as the shown production URL and the uptime target. Domain, application, DNS adapter, feature and dashboard browser tests hold it.

## 0.1.4 (2026-12-20)

### Builds

- A Dockerfile build no longer knocks its server offline: `buildah` runs in a low-priority, CPU- and memory-capped
  systemd scope (`CPUQuota` from the host's processors, `CPUWeight=20`, `Nice=10`, `IOWeight=20`, `MemoryHigh` from
  RAM) when systemd will take one, or as `nice -n 10` otherwise, so the agent's heartbeats keep their share of the
  machine. The agent's unit itself runs ahead of those children (`CPUWeight=500`, `Nice=-5`, `OOMScoreAdjust=-500`).
  On a 4 vCPU host a parallel compile inside the image had filled every core for minutes, the control plane marked
  the server offline after a minute without a claim, aborted the build and restarted it until it failed with "the
  server stopped responding on every attempt". Domain, buildah and install tests hold the headroom math, the wrap
  and the unit (decision 0194).

### Site

- Deploy and the gates refuse a malformed `WEFT_POSTHOG_KEY` before it can bake into weft.sh: the key must match `phc_` then at least 40 alphanumeric characters on one line (no whitespace, no shell noise). `cargo xtask check` holds the marketing site's PostHog bootstrap, `deploy.yml`'s validate-and-check-bundle steps, the live verifier's PostHog probes, and the dashboard CSP's `connect-src 'self'`. `.github/deploy/verify-live.sh` fails a deploy whose served `/_astro/*.js` has a bad key, lacks `product:"weft"` / `surface:"site"`, whose CSP blocks PostHog, or whose key gets HTTP 401 from PostHog `/flags/?v=2`.

### CLI

- `weft link` (no project name) recognises a GitHub `origin` remote even when git has rewritten it with a token in the URL (`https://x-access-token:…@github.com/…`), as CI and many agent environments do via `url.*.insteadOf`. It reads the remote as configured (`remote.origin.url`), not as a rewritten fetch URL, and still parses a userinfo HTTPS remote if one is stored that way. It only matched bare `https://github.com/` and SSH forms before, so linking from the checkout's remote failed with "is not a GitHub repository".

### Dashboard

- The Metrics tab's slowest requests each show a thin duration bar sized against the slowest in the list and tinted by HTTP status (5xx red, 4xx amber), with the same method, path, duration, status and time as before; on a narrow phone the bar sits full-width under the path. Busiest routes open as a period total, a stacked share of the top routes plus "Other" (the router's `(other)` folded in), and ranked rows with count and share, with a toggle for the full table of up to 50 — still using the tab's existing range control. Answer latency is drawn as each bucket's p50 → p95 range from the figures the servers already return, with no invented SLA target. Unit tests hold the bar math, route folding and ranges; browser tests hold all three at desktop and phone widths in light and dark with no sideways scroll.

## 0.1.3 (2026-12-20)

### Builds

- Unpinned Node.js projects (no project override, `engines.node`, `.nvmrc` or `.node-version`) build and run on **Node 22 LTS**, not the newest LTS line. Active LTS past 22 removes APIs production apps still need (for example `SlowBuffer`). Precedence is project `node_version` → `engines.node` → `.nvmrc` → `.node-version` → Node 22 LTS. Domain and toolchain tests hold that a published Node 24 or 26 LTS never becomes the default.
- Projects can set a Node version override (`weft projects create --node-version <ver>`, `weft projects update <name> --node-version <ver|auto>`, `POST`/`PUT /v1/projects`, or the dashboard's Settings tab under Runtime) that wins over repo pins. Empty or `auto` clears it back to auto-detect. Invalid values are refused. Domain, application, feature and dashboard browser tests (desktop and phone widths) hold create, update, clear and rejection.

### Projects and domains

- A project whose production answers on a verified custom domain is shown, and linked, at that domain everywhere production's address appears: the projects list, the project's page header, the production deployment, deploy and redeploy answers, and the CLI and MCP, which read the same API. It showed `https://<project>.<platform domain>` even when the project had a verified custom domain. A domain counts as verified when it is live with a valid certificate, live over HTTP where no public authority issues one, or through Cloudflare while production serves a certificate for it; a domain still waiting for DNS, pointing elsewhere or without its certificate does not. Of several verified domains the shortest is shown, then the first by name, as `VERCEL_PROJECT_PRODUCTION_URL` is picked, so an apex wins over its `www`. A project with no verified custom domain keeps `<project>.<platform domain>`, and a private project `http://<project>.internal`. Domain, control plane and dashboard browser tests (desktop and phone widths) hold it.
- Uptime checks ask production at the same address: its verified custom domain when it has one. They asked `<project>.<platform domain>` only, so a project whose platform name did not answer over HTTPS was shown "Down" while its custom domain answered visitors. A use case test and a control plane test hold it.

### Dashboard

- Active deployments and servers still provisioning show a Live Run Timeline card: collapsed with step progress and elapsed time, expandable to discrete steps (Clone → Build → Health check → Cutover & TLS, or Create droplet → Install runtime → Connect edge → Ready), live sub-status from agent `weft:progress` log lines, a retry branch that collapses to a ↻ N pill after recovery, and raw logs one click away — never a fake percentage. The API may answer an optional `timeline` on each deployment and provisioning server (decision 0224). Idle ready or online rows stay flat until Run details is opened. Unit and browser tests hold it at phone and desktop widths in light and dark.
- A production that is down says how long it has been down ("Down for 7m"), the same in every time zone, and the badge opens, by tap, click or keyboard, since when it has been down in the reader's own time zone and why the checks failed. The reason was only in a hover title, which a phone cannot show. Unit and browser tests hold it.
- Destroying a server Weft made asks for its id first in a confirmation that names the exact impact: which apps it hosts and which have no other server (those go offline), that the cloud VM and its disk are permanently deleted, any edge holder or standby role, and how the cloud account's server count changes. The Destroy button is a danger action, kept apart from Diagnose and Drain on desktop and phone so it cannot be fat-fingered. Removing a BYO server and draining one name the same kind of impact before the typed confirm. Revoking an SSH key, stopping someone from opening previews, and turning share links off also ask for a typed confirm first.

### Billing

- Team, Plan, and `weft billing` say what a month really costs after the discounts on the team's Stripe subscription: `On: 2 servers, $0.00 a month (100% off forever)` for a 100% off forever coupon, `On: 2 servers, $1.00 a month (80% off forever)` with `EARLY25`, and extra servers discounted the same way, where they said the list price (`$5.00 a month`). The discounts are read from Stripe's `discounts` array (and the older `discount`), kept with the team's billing whenever Stripe's webhook or the quantity pass reads the subscription, and read again from Stripe whenever the plan is read, so a coupon applied or removed at Stripe, or one on a subscription from before, shows without waiting for a new webhook. An amount off never takes the price below $0.00, and a discount past its end no longer counts.

## 0.1.2 (2026-12-20)

### Site

- weft.sh calls Weft open code, source-available under FSL-1.1-ALv2: the code is open to read, and anyone can self-host it. The home page's description and badge, the "No lock-in, ever" feature, the answers on Weft going away and on switching to self-host, and `llms.txt` said otherwise, as did the README's licence section's silence and the working guide. A site scenario reads every page, its title and meta tags, the Markdown the site serves, and the repository's own copy (the site, the dashboard, the README, the guides, the skill and the working guide), and fails if any of it calls Weft open source.
### Projects

- `weft projects delete <name>` (`DELETE /v1/projects/{name}`, and a Delete project line last on the dashboard's Settings tab, confirmed by typing the name) deletes a project with everything kept for it: its deployments, variables, custom domains, logs and the rest, and the agent tokens made for it. Its servers stop its apps, frozen ones too, stop answering for it, and get back the memory it reserved on them. Its name is free again. Only a person or the operator deletes a project, never an agent token (decision 0193).

### Environment variables

- `weft env set <project> <key> --environment both` sets the variable for production and previews, as leaving `--environment` out does and as its help says (`production, preview, or both comma-separated [default: both]`). It was refused with "`both` is not an environment: use production, preview, or both". A domain test and a feature scenario hold `both`, `all`, each environment and the default.

### Builds

- Projects can set a custom relative Dockerfile path (`weft projects create --dockerfile <path>`, `weft projects update <name> --dockerfile <path>`, or in the dashboard's Settings tab under Container build (Buildah)) to build a Dockerfile outside the root (such as `ci_cd/Dockerfile`) with the project's directory as build context, or `none` to skip a root `Dockerfile` and run native framework auto-detection instead. Paths are validated to reject absolute paths, `..` traversal, and empty segments; a missing custom path stops the deploy instead of falling back to static files. Domain, config-resolution, application, CLI, and dashboard browser tests hold custom paths, traversal rejection, and `none`.
- buildah resolves unqualified Docker Hub image names (such as `FROM node:22-alpine` or `COPY --from=user/repo:tag`) without failing on a missing search registry: Weft's server installer writes `/etc/containers/registries.conf.d/99-weft-dockerhub.conf` with `unqualified-search-registries = ["docker.io"]`, and the buildah adapter ensures the same drop-in (falling back to the agent user's containers config directory when running non-root) before every build so existing servers are fixed on upgrade. Unit and installer tests hold both.
- A Dockerfile build is handed only the project's build variables its Dockerfile declares as `ARG` (and the proxy variables every build takes). buildah warned of every other one by name ("one or more build args were not consumed: [SECRET_KEY, ...]"), which wrote the names of a project's secret variables into its build log. The declared ones still reach the build. Unit tests of how the `ARG`s are read, and a buildah test of the build log, hold it.

### Self-hosting

- The control plane's pool to its Postgres database opens 10 connections at most, as before, or as many as `WEFT_DATABASE_MAX_CONNECTIONS` says, so a database shared with others, or reached through a connection pooler with a small pool of its own, can be given fewer. It must be 2 or more: listening for changes other control planes announce holds one connection of the pool for as long as the control plane runs. Anything else stops the control plane at start, saying what it takes.

### Servers

- buildah's store is pruned of what no build uses, so Dockerfile builds no longer fill a server's disk one build at a time. Each build of a project left the image its project's tag named before in the store, unnamed, and nothing removed it. Now `buildah rmi --prune` runs after every build, after every build job, every hour while the server is idle, and whenever the disk is under its floor (`WEFT_DISK_FLOOR`), before any build kept here is removed or any app is stopped. It keeps every named image (each project's latest and its base images, so the next build still reuses its layers) and removes working containers a stopped build left once no build is under way. Nothing is pruned while a build is under way, and buildah missing or failing never fails a build (decision 0192).

## 0.1.1 (2026-12-20)

### Dashboard

- The Domains tab shows each custom domain's DNS record as Type, Name and Value with a Copy button beside the name and the value, which says "Copied." once it copied, and says where the record goes above it rather than only to screen readers. Each domain's DNS and HTTPS checks are said apart, on their own lines under its badge. Before any domain is added, the tab says where the project's custom domains point (production's name for a subdomain's CNAME where Weft publishes it, and the server's address), with Copy buttons, so the DNS can be made before the domain is added. `GET /v1/projects/{name}/domains` answers that as `target`. Browser scenarios and unit tests hold the Copy buttons, the checks and the target.
- Sign in on weft.sh links to `/v1/auth/github` with no `next`, and a sign-in that named nowhere used to land on the plain "Signed in" page, a dead end. It now lands on the dashboard. A browser already signed in that opens `/v1/auth/github` goes straight on to the dashboard (or to `next`) instead of through GitHub again; one linking an installation of Weft's GitHub App still goes through GitHub. Tests hold both.

### HTTPS

- A host the certificate authority refused is asked for again after 30 seconds, then after 1, 2, 5 and 15 minutes, then after an hour at most, instead of a flat hour. A custom domain added before its DNS was made was held without HTTPS for an hour even once its DNS pointed here minutes later (calculator.example.com). The wait starts again from 30 seconds after a success, and when the host leaves the routing table and comes back. Router tests hold the schedule, the retry minutes after DNS is made, and both resets.

### Cloud accounts

- A team can pick the size of the servers Weft makes in its cloud account, from those the provider offers in the account's region, each with its vCPUs, memory, disk and monthly price (DigitalOcean, Hetzner and Vultr). Left alone, nothing changes: Weft makes servers of the size it picks (2 vCPUs and about 4 GB: `s-2vcpu-4gb`, `cx22`, `vc2-2c-4gb`). The connect form keeps the choice under "Advanced", which says what it comes to; a connected account shows its size on the Servers page, with "Change size" to change it for the servers made after. `weft clouds connect ... --size <size>` picks it when connecting, `weft clouds size <provider> <size>` changes it (empty goes back to the size Weft picks), and `weft clouds sizes <provider>` and `weft clouds sizes-for <provider> --region <region>` list what the provider offers. A size the provider does not offer in the region is refused, naming those it does, and nothing changes. The account's cost a month at most follows the size (decision 0191).

### Servers

- Edge mode (`POST /v1/edge`, `weft edge enable`, and the Servers page) now turns on with one online production server in a connected cloud account instead of requiring two up front: the permanent floating/Reserved IP is allocated and routed to the holder immediately with `standby` unset, and the reconciler automatically assigns a standby as soon as a second online production server joins (no toggle needed). Enabling with zero online production servers is still refused cleanly. The CLI and dashboard's Edge address section clearly distinguish single-server mode (no standby yet) from HA standby active, with unit, feature, and desktop/phone browser tests holding all states.
- A server's install puts `libatomic1` in place with its other packages. Builds and apps see the server's own libraries, and Node 25 and later from nodejs.org (26 among them) link `libatomic.so.1`, which a stock Ubuntu 24.04 server lacks: on a server Weft made, such a build stopped at `npm install` with "libatomic.so.1: cannot open shared object file". A server installed before gets it when it is installed again.
- Draining a server now moves an app that has never deployed successfully. Such an app is placed on the server but nothing of it is routed, so the server it moved to never saw the move and never staged it, and the move stayed booked ("is getting its build") until it was cancelled after 45 minutes. Every deploy meanwhile was built on the draining server, so when that server could not build (one made before `libatomic1` was installed), each deploy failed there. A deploy of an app with nothing routed that is moving is now built on the server it moves to, which then stages it and the move goes on. Regression tests hold both this and that an app already live keeps building where it is placed while it moves.

### Billing

- `POST /v1/billing/checkout` and the dashboard's Plan tab accept an optional `promo_code`. Only valid 100% off `forever` promotion codes skip collecting a payment method (`payment_method_collection=if_required`); temporary 100% off coupons, partial discounts, and checkouts without a promo code still require a card (`payment_method_collection=always`).

### Testing and deploy verification

- Browser E2E scenarios for the dashboard's Feedback dialog (`specs/features/dashboard/feedback.feature`) verify a single visible button at desktop (1280px) and phone (375px) widths, submission payload and success/error states, accessibility, and zero horizontal overflow.
- Phone viewport browser checks for both the marketing site and the dashboard now run at 375px width.
- `README.md` is now a tracked marketing-site input in `xtask`, with a unit test holding every source file in `web/site/src/docs-links.mjs` to the site gate.
- Added `.github/deploy/verify-live.sh` for comprehensive live production checks (pages, OpenAPI, assets, signed-out POST checks on `/v1/feedback` and `/v1/client-errors`, and optional deployed SHA verification) plus automated `bash -n` and temp-dir swap/rollback tests for `.github/deploy/install.sh`.

### The site

- The Pricing page's Teams plan says "Email for pricing" where it showed the mockups' placeholder, "[Team price]".
  Its "Talk to us" button still leads to the repository.

### Dashboard

- The Team page has a Storage tab (`/team/?tab=storage`) with the same section as the Servers page: connect the team's own S3-compatible bucket (AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2 or MinIO), see where it is and the key's id, never its secret, read the least-privilege policy the key needs, and disconnect it after typing its name. The secret field is cleared once the key is sent, whether the bucket connected or was refused. A connected bucket, on either page, shows the policy its key needs.
- In-app dashboard feedback: signed-in members can submit bug reports, feature ideas, or general feedback from a lightweight Feedback modal in the dashboard. Submissions post same origin to `POST /v1/feedback` (strict CSP intact; origin, session, size, and rate-limit checked) and forward to PostHog as `weft_feedback_submitted` labeled `product: weft`, `source: weft-frontend`, and `surface: dashboard`, attributed by team with query strings stripped and no personal login or email.
### Errors

- Where the operator set a PostHog key, errors go to PostHog's error tracking, labeled so they are told from other
  products' in one project: the control plane's panics and its answers of 500 or more as `$exception` with
  `source: weft-backend`, and the dashboard's unhandled browser errors, posted same origin to
  `/v1/client-errors`, with `source: weft-frontend` and `surface: dashboard`. Every event the control plane sends
  carries `source: weft-backend`, `product: weft` and `app: weft`, and so does every `$exception` and every dashboard
  error the control plane forwards. The marketing site captures its uncaught errors too, with
  `product: weft`, `source: weft-frontend` and `surface: site`. What is sent names the error and the route's pattern, never a
  request's body, headers, query string, or a person.

## 0.1.0 (2026-12-19)

The first release, 0.1.0, will hold everything below.

### Deploys

- Deploy from GitHub: a push builds on your own server. Next.js, Astro, SvelteKit, Nuxt, Remix, React Router, Vite
  and Node servers need no config; `vercel.json`, `platform.json`, a Procfile or a Dockerfile work too.
- A static site needs no config either, with any of Vercel's presets for one: Eleventy, Docusaurus, Hexo, Gatsby, Vue,
  Angular, Ember, Preact, Svelte, Create React App, Gridsome, VitePress, VuePress, Parcel, Sanity, Storybook and the
  rest. It is found, built and served from its framework's folder as on Vercel, an Angular app from the `browser`
  folder its build leaves.
- A Hugo or Zola site needs no config and no `package.json`: the server fetches the Hugo or Zola Vercel would use (the
  release `HUGO_VERSION` or `ZOLA_VERSION` names, else Vercel's default), checks it against what its publisher
  published (a Zola release from before GitHub kept digests, 0.5.0 to 0.20.0, against a sum Weft pins), builds the site
  with it and serves `public`, or the `publishDir` Hugo's config names.
- A Jekyll or Middleman site needs no config either, with or without a `package.json`: it builds on Ruby's official
  image, pinned by its digest, which the server pulls once and keeps, with the gems its `Gemfile` names installed by
  Bundler into the project as on Vercel, and serves `_site` (or the `destination` Jekyll's config names) or `build`.
- A build starts from what the project's last one kept, as on Vercel: its package managers' downloads and the folders
  its framework caches its work in (Next.js's `.next/cache`, Gatsby's `.cache` and `public`, Eleventy's `.cache`,
  Nuxt's `.nuxt`), unless the commit holds one of them, and up to 5 GB of it, as Vercel's limit is now.
- Every build runs at one path, as on Vercel, so webpack's caches in Next.js and Gatsby are used by the next build
  rather than made again.
- A single-page app (Create React App, Angular, Vue, Svelte, Ember and the rest) answers a deep link with its
  `index.html`, as on Vercel, after the deploy's own rewrites; Create React App's missing scripts stay 404s, and
  hashed files carry the cache headers Vercel's presets give them.
- A Gatsby site on Gatsby 4 or later is built as Vercel builds it: its redirects, trailing slash and path prefix
  route as on Vercel, a page it renders on request renders with its data and headers, and its Gatsby Functions answer
  under `/api/`. Its own `onPostBuild` still runs, first.
- A page a build's ISR renders (SvelteKit's, Astro's and Nuxt's `isr`, Gatsby's deferred pages) is kept by the router
  as on Vercel: rendered once, answered again until it expires, then rendered again behind the stale page, each page
  of a route kept apart, with Vercel's `x-vercel-cache`, its bypass cookie and its revalidate header.
- A build output's route transforms apply as on Vercel: a route can set, add to or take away the request's headers and
  query parameters and the response's headers, and set the path its function is given, so a visitor's own
  `?__pathname=` never picks which page a SvelteKit site renders and keeps.
- A build output's routes that ask for a header, a cookie, a query parameter or the host (`has`, `missing`) match only
  the requests that hold it, as on Vercel, so a route for Next.js's flight data or for signed-in members answers only
  them, and a condition's named groups fill the destination; a route whose condition cannot be read is left out and
  named on the deploy, and middleware runs without it.
- A vercel.json or platform.json route the router could not serve stops the deploy, which says why, and production
  stays as it was: a pattern JavaScript's regular expressions do not have (a conditional, a subroutine call) or a
  `{...}` group. Such a deploy used to go ready and answer every request with 503. A build output's route that uses
  one is left out and named on the deploy, as one that cannot be read is.
- vercel.json's rewrites, redirects and headers whose conditions test a value (`{"eq": "admin"}`, `pre`, `gte` and the
  rest) apply only to the requests that pass the test, as on Vercel, where they applied to any request that had the
  key; and a condition a visitor's value keeps a pattern from judging never lets a route apply.
- What a rule's conditions capture fills it, as on Vercel: in vercel.json, a cookie, header or query parameter given no
  value fills `:name` in the destination and in header rules, as do a value's named groups and a host matched by a
  pattern (`:host`); a build output's routes fill `$name` and `$host` the same way. A query parameter's value arrives
  escaped, so a visitor cannot change the shape of the URL it lands in.
- A vercel.json rewrite hands on the parameters its destination does not use in its query, and keeps the visitor's
  query over the destination's, as on Vercel: `/blog/:slug` to `/post.html` asks for `/post.html?slug=hello`, and a
  destination with a query of its own no longer drops the visitor's on its way to the app.
- A route's `env` fills the project's variables it lists where it sends a request, as on Vercel: a vercel.json rewrite
  or redirect to `$API_ORIGIN/:path*` with `"env": ["API_ORIGIN"]` reaches each environment's own origin, and a build
  output's routes and transforms fill theirs in their destinations, headers and arguments. The router is given only the
  variables some route lists.
- Each repository builds on the Node and package manager it asks for, which the server fetches and checks against
  what nodejs.org and the npm registry publish: npm, pnpm (from pnpm 12, its own program for the server, which pnpm's
  install script would put in place), Yarn and Bun. A command that runs pnpm, Yarn or Bun in a repository that
  names no package manager, as a monorepo's app folder deployed on its own may, gets it at its latest. An app in a
  folder of a workspace builds with the workspace's package manager, at the version its `packageManager` names, as
  `weft dev` runs it. A pnpm lockfile with no `packageManager` builds on the pnpm its version was written by, as on
  Vercel: pnpm 10 for today's lockfiles.
- A build command, a release command and `weft run` find the programs the project's dependencies installed by their
  names alone (`storybook build`, `prisma migrate deploy`), in the app's folder and at the top of the workspace it is
  in, as Vercel's builds find them.
- Express, Hono, Fastify, Koa, H3, Elysia and NestJS servers made for Vercel deploy with no `start` script and no
  edits: Weft runs the file that imports the framework, as Vercel does, in JavaScript or TypeScript, whether it exports
  its app or listens on a port of its own, with the files in `public` served first. A `server.js` with no `start`
  script runs the same way.
- Functions in `api/` run with no configuration, as on Vercel: each Node file there answers at its own path
  (`api/users/[id].ts` at `/api/users/42`), with Vercel's helpers on the request and response, web-standard handlers
  and edge functions, beside the site's own files. Their source, and `package.json` and the lockfiles, are never
  served, and no deploy serves a function's source any more, whenever it was built. Two functions that would answer
  the same path stop the deploy; a function in a language Weft does not run is named on it. Beside an Express or Hono
  server made for Vercel, they run in the server's own process, on Node or Bun, and the server answers every other
  path. Beside Next.js, Nuxt, Nitro, SvelteKit or Astro running their own Node server, they now run too, loaded into
  that server before it starts; Next.js keeps its own API routes under `/api`.
- `bunVersion` in `vercel.json` or `platform.json`, and `engines.bun` in `package.json`, run such a server on Bun, as
  on Vercel: Weft fetches the newest Bun beside the package manager that installs the app, and `engines.node` keeps
  the app on Node, with a warning that says so. An Elysia server that only calls `listen` now runs. A site's
  functions in `api/` that ask for Bun the same way now run on Bun too, as on Vercel.
- A build output's functions that ask for Bun in their `.vc-config.json` (`runtime: "bun1.x"`) now run on Bun, as on
  Vercel, fetched once the build has run, and the output's Node functions beside them on Node.
- A Nitro server deploys with no deploy config: Weft builds it with `nitro build` (or its `build` script) and runs the
  server Nitro builds, on Bun where it asks to, as a Nuxt app's does too.
- Builds see the variables Vercel gives its builds (`VERCEL=1`, `CI=1`, `VERCEL_ENV`, `VERCEL_TARGET_ENV` and the
  `VERCEL_GIT_*` ones), and a variable the project sets wins. So SvelteKit's default `adapter-auto` builds and is
  served as on Vercel, a page it renders on request at `/` included. Nitro and Nuxt builds are not told they are on
  Vercel, so they still build the Node server Weft runs, and `@nuxt/image` serves its own images, unless their config
  names a preset. With `CI=1`, a lockfile out of step with `package.json` fails pnpm's and Yarn's install, as
  on Vercel.
- Builds also see where the deploy is reached and which deploy it is, as Vercel names them (`VERCEL_URL`,
  `VERCEL_BRANCH_URL`, `VERCEL_PROJECT_PRODUCTION_URL`, `VERCEL_PROJECT_ID`, `VERCEL_DEPLOYMENT_ID`), and the
  `ignoreCommand` gets `VERCEL_GIT_PREVIOUS_SHA`, so `turbo-ignore` compares with the commit the branch last went live
  with. The running app, its crons' commands and `weft run` now see Vercel's variables too (all but `CI`), so Next.js
  names the deploy's own address in its Open Graph images where it named `localhost`, and Auth.js and NextAuth trust
  the address they are reached at with no `AUTH_URL` or `NEXTAUTH_URL`. A variable the project sets still wins; an app from a Dockerfile sees none of them.
- A framework's build sees those variables under the prefix its client code reads, as Vercel copies them:
  `NEXT_PUBLIC_VERCEL_URL`, `NEXT_PUBLIC_VERCEL_ENV` and the rest for Next.js, and `VITE_`, `PUBLIC_`, `GATSBY_`,
  `REACT_APP_` or `NUXT_ENV_` for Vite, Astro, Gatsby, Create React App and Nuxt, so a page's browser code can name the
  deploy's address. A variable the project sets is never copied over.
- Builds, the `ignoreCommand` and the running app are told what the commit says and who made it
  (`VERCEL_GIT_COMMIT_MESSAGE`, `VERCEL_GIT_COMMIT_AUTHOR_NAME`), so an `ignoreCommand` can skip the push whose commit
  message asks, as on Vercel.
- A deploy GitHub pushed is told the repository's id, the login of the commit's author and the pull request open from
  its branch (`VERCEL_GIT_REPO_ID`, `VERCEL_GIT_COMMIT_AUTHOR_LOGIN`, `VERCEL_GIT_PULL_REQUEST_ID`), at build and run
  time and in the `ignoreCommand`, so one can build only the pushes that have a pull request.
- Next.js runs with `next start` on the port Weft gives it, never the app's own start script, which Vercel never
  runs: a microfrontend's app whose script names its own port deploys. A `vercel.json` naming several `services`
  says to deploy each as a project of its own, where it failed on its first rewrite.
- A Hydrogen 2 storefront deploys as on Vercel: its Oxygen worker runs after the files in `dist/client`, with no cache,
  and with Shopify's demo store and a known session key, said in its log, until the project sets `PUBLIC_STORE_DOMAIN`
  and `SESSION_SECRET`.
- A `vercel.json`'s top-level `env` reaches the running app, its crons' commands, `weft run` and `weft dev`, as on
  Vercel, and no longer its build, which gets `build.env` alone; the project's own variables still win over both.
- A server made for Vercel (Express, Hono, a `server.js` and the rest) has the `public` folder its build writes
  served before it, as on Vercel, not only one committed to the repository.
- A preview for every branch, behind GitHub sign-in, linked from its pull request with a smoke test and a
  screenshot; share links for reviewers without GitHub, and bypass tokens for CI and coding agents.
- Production on your own domain, with HTTPS certificates each server gets for itself, a check of the DNS record it
  needs, and rollbacks and promotes in one command.
- A domain another team has added is yours once you prove it in DNS: `weft domains add` says the TXT record to make
  at `_weft.<domain>`, and added again with it in place, the domain moves to your project. The team it leaves is told
  it moved, and never to whom.
- `weft deploy --folder` deploys a folder from your machine; `weft dev` runs an app locally with its preview's
  variables; `weft run` runs a one-off command beside a deployment.
- Changing a variable deploys again what each environment runs, so it takes the new value (`--no-redeploy` waits for
  the next deploy).
- Every release is first tried on a corpus of public projects made for Vercel, each deployed with no edits: one that
  deployed on the release before and does not now holds the release back.

### Servers

- Connect an Ubuntu or Debian server over SSH, or have Weft create one in a connected DigitalOcean, Hetzner or Vultr
  account, locked down from its first boot.
- Connecting a cloud account checks its region with the provider first and, for a region it does not have, names those
  it does; a token the provider refuses says what token to make instead, as narrow as that provider allows.
- The dashboard's form for a cloud account says what token to make for the provider chosen, and `weft clouds connect
  --help` names each provider's narrowest, before a token is asked for.
- An install, over SSH or by the self-hosting script, caught by an Ubuntu or Debian mirror part way through a sync
  fetches the archive's indexes again, for up to two minutes, rather than stopping at apt's first "Mirror sync in
  progress?".
- An install on a server whose own updates are running, as a fresh server's often are when it first boots, waits up
  to five minutes for them to finish rather than stopping at apt's "Could not get lock"; a package the mirror refuses
  is tried again with fresh indexes, three times.
- Installing Weft leaves the server's other services running: Ubuntu's needrestart no longer restarts them as apt
  runs, and CRIU is installed in the same run as the rest, which makes the install quicker on a small machine.
- An install over SSH that is still running after ten minutes says how far it got: the error carries what the install
  script had printed by then, where it said only that it ran out of time.
- A fresh Ubuntu server connected over SSH has its agent calling in under 2 minutes and a Next.js app live on it in
  under 5, built there from nothing, with a change to it live in under 3 more; and self-hosting reaches a first deploy
  in under 10. Timed on fresh machines by `tools/timed-test.sh` before each release.
- Weft is tried on a fresh machine of every system it supports (Ubuntu 24.04 and 26.04, Debian 13), on x86-64 and on
  arm64, before each release: installed over SSH, an app deployed, frozen and woken (`tools/vm-test.sh`).
- Every app and build in a container of its own, held to its memory, CPU and process limits; a build serves, and is
  configured by, its own files and nothing else on the server, whatever links it leaves.
- `WEFT_RUNTIME=gvisor` runs each app and build under gVisor's own kernel instead, with the same limits and the same
  network of its own, whether the agent runs as root or as its own user.
- Idle apps freeze and wake on the next request, so one server holds many. Fifty visitors arriving at once at a
  frozen app are all answered by it once it wakes.
- On a server Weft installs, a frozen app keeps what it had in memory and wakes where it was, where the system has
  CRIU: its apps run in a runtime service of root's beside the agent, which only the agent may ask.
- Ubuntu 24.04, whose archive has no CRIU, gets it from CRIU's own PPA, trusted by its key alone and for CRIU alone,
  so frozen apps on the servers Weft makes wake where they were too.
- The runtime service moves to each release its server's agent moves to, fetching and checking it itself, and its apps keep serving through the move.
- Measured on real binaries by `tools/load-test.sh`, which holds each release to these targets: the router adds
  under a millisecond to an app's answers at the 95th percentile, a frozen app's visitors wait under a second,
  and the agent peaked at 11 MB serving nine apps.
- What a connected server costs the hosted control plane is measured on real binaries by `tools/cost-test.sh`, which
  holds each release under the $0.25 a month we aim for: forty busy servers cost the control plane and its database
  $0.17 a month each, priced on DigitalOcean. A server's routing table now takes the same few reads however many
  projects its team has and however many teams there are.
- Apps keep serving, and previews stay behind sign-in, while the control plane is down; a deploy waits until it is
  back.
- A server that fails, its agent quiet for half a minute and its router answering nothing from outside, has its apps
  started at once on the team's other servers that have room, each told once in the activity log. A server only cut
  off from Weft, its router still answering, keeps them. An app no other server takes waits for a server: with a
  cloud connected, the autoscaler adds one, and the app starts on it. The entry that says a server went offline says
  what became of its apps: serving as they were, started on other servers, or waiting for one; where its router was
  not reached, it says why: no answer in time, a refused connection, or a private address Weft does not ask. A
  server quiet as long as a failover waits shows nothing of what its apps were doing when it was last heard from, and
  an offline one no room it does not offer, in `weft servers list`, the deployments and the dashboard, which says
  under its red badge what becomes of the apps still on it. An app that was moving onto a server when it failed starts
  on another the same way, and its move stops, said once.
- A server whose apps were started elsewhere is told offline at once, and mailed to the team's confirmed addresses,
  even when it is back within the minute that would otherwise make it offline; it is told back once its agent calls
  again, never before, and how long it was gone is said in seconds when that is under a minute.
- Tested through outages by `tools/chaos-test.sh` before each release: the control plane down, the bucket out of
  reach, the server cut off from the control plane, and the server restarting with everything on it killed. Every
  visitor is answered until the restart, the apps come back from what the server kept after it, and each part
  carries on by itself once what it lost is back.
- The hosted plan is tested against Stripe itself, in test mode, by `tools/stripe-test.sh`: a team pays at Stripe's own
  checkout page, and its plan follows Stripe's own webhooks as its servers grow, a card is declined and replaced, and
  the plan is cancelled and paid again at a new link, while its app keeps serving and only new deploys wait for a card.
- Stripe's checkout page for the hosted plan offers a promotion code field, so a team can pay with a code for a coupon the operator made in Stripe.
- An app whose network on its server ended while it ran (its pasta crashed or was killed) starts again, where it read
  as running and its port took connections that nothing answered.
- A request for an app its server is starting again, after a restart of the server, waits for it, as for a frozen
  app's wake, where the router answered 502 from where the app had listened before until it was back: a browser is
  shown a page that reloads itself after two seconds, anything else a retryable 503 after thirty.
- A request that reaches an app as it closes a connection it kept open (Node closes one idle for five seconds) is sent
  again on a new connection, where the visitor was answered 502 by an app that was serving: only a request with no
  body whose method may be repeated (GET, HEAD, OPTIONS, PUT, DELETE), so a form or an order is never sent twice.
  So is a background job's delivery, with its payload, where such a close spent one of its attempts before the app
  saw it and it waited out a backoff; a visitor's POST is never sent twice, whatever headers it carries.
- Scaling: replicas on a server first, more of them as requests pile up or as an app answers slower while they
  wait (one that answers one request at a time gets a second replica before eight are in flight), then servers
  added and removed in a connected cloud, up to a limit you set, with what it costs a month; apps move between
  servers without dropping a request.
- A production that keeps its server busy spreads to another of the team's servers, cloud connected or not: its web
  processes run on both, its names point at both, and a router that cannot serve a request yet sends it on to the
  other over the encrypted channel between the team's routers. Crons, workers and jobs stay on the app's first
  server, and a server the app spreads to builds it from the same commit when the team has no bucket. A deploy rolls
  across them, each server sending visitors on to one that runs the new revision until it runs it too (`weft
  deployments list` and the dashboard say "srv_2 sending on" meanwhile, where they said it ran there), and when the
  app's first server fails, one it spreads to becomes its home and keeps serving, with nothing to build. Once the app is
  quiet, or its server is drained, the spread leaves: the names stop pointing at it, it serves what still reaches it
  for ten minutes, then it stops. Previews and private projects never spread. `weft servers list` says which apps a server runs as spreads, and `weft deployments list`
  and the dashboard which servers production runs on.
- Edge mode: one stable address held by two cloud servers, failing over between them. A production spread across
  servers shares the edge's visitors too: each connection goes to the next server serving it, in turn.
- Agents update themselves to signed releases in stages, with a kill switch, and the router moves to each new
  release without refusing a visitor, as it does when a server is installed again (servers installed before this need
  installing again once). Every release is
  tested upgrading from the two before it and then going back to the one before, on the same database, its apps
  serving what the newer one deployed, with visitors on them, every one of them answered.

### The rest of a platform

- Encrypted environment variables per environment, logs, metrics, uptime checks and alerts by email.
- Crons, as requests or as commands; background jobs; files in your own S3-compatible bucket, and the `@weft/app`
  SDK for both from your app's code.
- A firewall and rate limits per project, and a signed header that tells your app who opened it.
- Builds kept in your bucket, with their dependency, image and page caches; a build made while the bucket is away
  reaches it once it is back.
- A bucket that stops answering a server reads as degraded: `weft storage show` and the Servers page name each server
  it does not answer, since when and why (a permission it lacks, or that it cannot be reached), and `weft servers
  diagnose` says it of the one, until it answers again: the server tries it once a minute, so the notice goes within
  about 80 seconds of the bucket coming back.
- Import a project, its variables and domains from Vercel.
- Private networks: put a team's projects in a network (`weft networks`) and their apps call each other at
  `http://<project>.internal` through the router, with no secret in their code, on one server or across the team's;
  apps no network joins never reach each other but through their public addresses, and a private project
  (`weft access private <project> on`) has none: no name in DNS and no custom domain.
  Production calls production and a preview the same branch's preview, as Vercel's Related Projects pairs them; the app
  is told who called in a header the server signs, and the called project's access log counts each call, let in or
  refused, with who called and why. A refused call is told why, naming the app that called and the one it called.
  A call follows an app that moves to another of the team's servers, from the moment it runs there.
  An app still calls the team's other apps when another program on its server takes the port Weft chose for its calls
  before the router listens on it: the app is given another port, where before it started without its calls.
  `weft servers diagnose` says when a server runs apps as plain processes, so its apps cannot reach a private network.
  A `vercel.json` or `platform.json` whose `relatedProjects` names up to three of the team's projects (by name, Weft
  id, or the id a project imported from Vercel had there) gives the build and the app `VERCEL_RELATED_PROJECTS`, as
  Vercel does: each project's production address, and the same branch's preview where one is ready.
  A private project's crons run and its background jobs are delivered, as any production's are.
  A private project's pull requests name the address its networks reach its preview at, `http://<project>.internal`,
  and say it has no public address, in place of a link nobody could open.
  A private project is not checked from outside, where it has no address, so its team is never told its production
  is down for that.
  A private project's deployments, its page and the list of projects name the address its networks reach it at,
  `http://<project>.internal`, marked private and not as a link; `weft uptime` says nothing checks it from outside, and
  its Domains tab says why it can have no domain.
  A project's Access tab says whether it is private, and a member makes it private or public again there, as
  `weft access private` does; a project with custom domains is refused, and told why.
  A team's private networks have a page in the dashboard, reached from the list of projects and from each project's
  Access tab, which says the networks it is in: a member makes a network, puts projects in it and takes them out, lets
  its previews reach production, and deletes it, as `weft networks` does.

### Security

- The activity log writes down every request the API refused, with why, once a minute for each caller and operation,
  and every read of a project's variables' values or a server's install script, so a team sees an agent token trying
  what it may not, and who read its secrets.
- The dashboard's activity log marks each request the API refused as refused, with why, and says in words who read a
  project's variables or a server's install script.
- A server's first install checks Weft's signature on the release before it unpacks anything, as its agent does for
  every update, so a mirror or a release host that is not Weft's cannot hand a new server an agent of its own.
- No app, build, one-off command or command cron can make a user namespace, or reach the kernel's keyrings, eBPF,
  io_uring, `userfaultfd` or perf events: each is refused as a kernel without it would answer, so a program that can
  do without one goes on. Threads and processes start as before.
- The control plane follows no redirect from a vendor's API, so no key or token it sends there reaches another host.
- A browser that has had an app, a preview or the dashboard over HTTPS is told to come back to that name over HTTPS
  alone for two years (`Strict-Transport-Security: max-age=63072000`, as Vercel says of a custom domain), so nobody on
  its network can keep it on plain HTTP. A deploy that sets the header itself keeps its own.
- Servers are reached over SSH only at public addresses, unless a self-hosted control plane is told otherwise
  (`WEFT_SSH_PRIVATE_ADDRESSES=1`).
- Every SSH session Weft opens on a server (to install it, rotate or revoke its key, or take itself off) is in the
  team's activity log under whoever asked, as it begins and as it ends: the server, the user and address it signed in
  as, with Weft's key or a one-time password, what it was for and how it went. What Weft hands the server is never
  written down, and a session the log cannot take is never opened.
- A self-hosted control plane logs, as it starts, every host it will reach, so a firewall can let out only those.
- A client that sends its request slowly, or never finishes it, holds no connection to a server open: the router gives each connection 10 seconds for its first bytes, 10 more for its TLS handshake and 30 for each request's head, and closes a connection left idle between requests after 30 seconds.
- No app, build or one-off command reaches a cloud's metadata service (169.254.169.254, and AWS's and Google Cloud's IPv6 addresses): it held a server's agent key on servers Weft makes, and an instance's own cloud credentials on servers people bring. Apps already running are closed off as their server's agent is upgraded; an app that needs cloud credentials is given them as variables.
- The dashboard runs only the code it was built with: each page's policy names its own inline scripts, so a script
  slipped into a page does not run, and no other site can frame it.
- The dashboard and `@weft/app` never send a name of `.` or `..` in a request's path, which a browser or Node's
  fetch reads as a step up the path, so a call cannot reach another route than the one asked for.
- A build whose repository leaves a link where Weft writes the files it runs an app with (`.weft`, or a folder above
  the project's directory) fails, rather than writing them wherever the link leads on the server.
- Every app, build and `weft run` on a server has a network of its own: it reaches the internet and its own port, and
  the router reaches it, but nothing else on the server's loopback is in its reach, not another app (a preview cannot
  reach production around the router), not the router, not a self-hosted control plane or its database.
- Who a visitor is, when another of the team's servers forwards them (the server an app moved from, an edge server),
  is believed only from that server's router, proven by its own key: an app on that server cannot name a visitor to
  another project's firewall, rate limit or access log.
- Weft's own cookies (a preview's sign-in, share link and bypass token, and the dashboard's session) are kept to the
  host that set them over HTTPS, so no app or preview, even one under the same domain, can set one to open a preview
  or sign someone in as another person. Whoever is signed in to a preview or the dashboard over HTTPS signs in again,
  once. A self-hosted control plane says as it starts whether previews share a site with its apps or with itself, so
  that an app's cookies reach between them, and how to give previews a domain of their own. Self-hosting keeps the
  previews domain `WEFT_PREVIEWS_DOMAIN` names each time it runs again, where it put previews back under the apps'.
- A self-hosted control plane started with a secret key that does not open every value it keeps does not start, and
  says how many values it cannot open and which setting would; `WEFT_SECRET_KEY_LOST=1` starts it anyway, those values
  left as they are, unread. While the secret key changes, it holds the next key beside it (`WEFT_SECRET_KEY_NEXT`, then
  `WEFT_SECRET_KEY_BEFORE`) and seals every value again under the new one.
- `weft secret-key status` (and the API and MCP tool beside it), for the control plane's operator alone, says where a
  change of the secret key stands: the keys it holds, the values still under the key before, the servers that have not
  called in on the new key and the deployments to deploy again, and once nothing is left, that
  `WEFT_SECRET_KEY_BEFORE` may go.
- A self-hosted Weft changes its secret key in one command: `self-host.sh rotate-secret-key` switches the control plane
  to a new key with the old one still accepted, waits for every value to be sealed again and every server to call in,
  and removes the old key once nothing is left under it. What it waits on people for, a deployment to deploy again or a
  server to bring back, it names; run again, it carries on from there.
- A server's install no longer holds a key that lasts: the install script, `weft servers install-script` and a cloud
  server's first boot (which its cloud keeps as user data, readable from the server) carry an install key, which Weft
  answers with the server's own key. The agent keeps that key where only it can read it, and once it has used it, the
  install key opens nothing: a copy from the user data, the install's files or a terminal is refused, and Weft logs
  that it was tried. Installing a server again gives it a key that works.
- Each server's agent makes a key pair of its own when it is installed, kept where only it can read it, and signs every
  call it makes to Weft with it, over what the call asks and when. The first install key it signs ties the key pair to
  the server, and from then on neither the install key nor the server's own key opens anything for a call that key pair
  did not sign: a copy of the agent's key taken from the server, a log or a backup is refused, as is a copy of the
  install used by anyone after the agent, and a signed call sent again more than five minutes after it was signed, or
  with another path or body. A server installed before this ties the key pair its agent signs with first. Installing a
  server again ties the new agent's key pair.
- A team cannot keep a custom domain from the team that owns it: whoever proves in DNS that a domain another team holds
  is theirs, with a TXT record bound to their own team, takes it, and a record one team makes proves nothing for
  another.
- One caller cannot take Weft's API from everyone else: it takes at most 1,200 requests a minute from each person and
  agent token, 6,000 from each team's people and agent tokens together, 6,000 from each app's own key and 6,000 from
  each server's agent, and tells whoever sends more how many seconds to wait (`429` with `Retry-After`; the CLI exits
  9). What it refuses is not done; a server's agent waits that long and sends it again. A self-hosted control plane's
  operator sets each (`WEFT_API_LIMIT`, `WEFT_TEAM_API_LIMIT`, `WEFT_APP_API_LIMIT` and `WEFT_SERVER_API_LIMIT`, as
  `1200/60` or `off`), and the operator's own token is never held back.
- One app cannot fill its server's disk and take the other apps down with it: the server keeps 10% of its disk's space
  and 5% of its inodes free. When it runs short, it first removes builds no address serves any more, oldest first, and
  then stops the app that wrote the most, keeping its files. Its visitors are answered 503 with why, its project's log
  and `weft deployments list` say why, and a deploy starts the new revision. Nothing new builds or runs while the disk
  is short, and the build or command says why. A self-hosted server's operator sets the floor (`WEFT_DISK_FLOOR`, a
  percent).
- One share link can be stopped without stopping the others: `weft share-links revoke` (or Revoke beside it under the
  Access tab's Share links, the API, or an agent's MCP tool) revokes a link, and every server refuses it within
  seconds, in a browser that already opened it too. `weft share-links list`, and Manage beside Share links, show each
  link the project has that has not run out: the branch it opens, who made it, until when, and who revoked it. `weft share` prints the new link's id and the commands that stop it, and the project's logs
  name the link each visitor came in by. Links made before this cannot be revoked alone; they run out within 30 days,
  and turning share links off still stops them all.
- A server's router that restarts (an install, an upgrade, a reboot) keeps who it let in and refused in the minute it
  stopped in: the project's access log had lost that minute's part from before the restart.
- Production's own key (`WEFT_TOKEN`) can be rotated alone when it leaks: `weft app-key rotate` (or the API, or the
  MCP tool `rotate_app_key`) refuses the old key from its answer on and deploys production again, so its app is given
  the new one; jobs already queued are still delivered. `weft app-key show` (`get_app_key`) says when it was last
  rotated, by whom, and whether production holds the key now in use; so does the dashboard's Settings tab, which
  rotates it once the project's name is typed. Before, stopping one app's key took changing `WEFT_SECRET_KEY`, which
  changes every app's key.

### Ways in

- The web dashboard, the `weft` command line (`--json` on every command) and an MCP server, all generated from one
  contract, and a skill that teaches coding agents to deploy and debug.
- An agent that drives a browser of its own, as agent-browser does, can tell every control on every dashboard page
  apart by its role and name: each deployment's Promote, each server's Copy and each Save says what it acts on, and on
  the Servers page, with a server's, a cloud account's and a bucket's forms open together, each Connect says what it
  connects and the bucket's region field is "Bucket region".
- The dashboard's dialogs that ask for a thing's name before it goes (a variable, a domain, a token, a network) open in
  the middle of the window over the page, with their title and what they will do in view; they had opened at its top
  left, their title above the window.
- Self-host the control plane on your own server in one command, or use the hosted service. Run the same command
  with `WEFT_VERSION` naming a release to upgrade to it, or to go back to the one before, with every visitor
  answered.
- The HTTP API as an OpenAPI 3.1 document, served by every control plane at `/v1/openapi.json`, to generate a
  client from.
- Connect an MCP client to the control plane itself, with no `weft` binary: `claude mcp add --transport http weft
  https://<control plane>/v1/mcp`. The client opens your browser, you sign in with GitHub and allow it, and it gets a
  token of its own for 90 days; a client given a token sends it as a bearer token instead.
- `weft login` signs in from Chrome: confirming on its page hands the CLI its token, where Chrome had refused to send
  the browser on to the CLI and the CLI waited until it gave up.
- What weft.sh promises (every page's own title and description, calls to action that are counted, the footer's
  links, pages that work on a phone and with a screen reader, docs whose every link leads somewhere) is written as
  plain-words scenarios in `specs/features/site`, run in a browser before each change lands.
