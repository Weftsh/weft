# 0055: Production is checked from outside once a minute, and its going down and coming back are logged once each

Date: 2026-12-03. Status: accepted.

## Question

The PRD lists uptime monitoring among the "missing ops basics" of the platforms it learns from, and says "ship
uptime checks and log retention in v1". It promises nothing of a customer's compute ("we do not promise uptime of
customer compute"), so the check is for the customer: is my app answering, since when has it not, and was I told?
Who checks, how often, from where, what counts as down, how is a person told, and what is kept?

## Decision

- **The control plane checks each project's production once a minute, from outside**: a `GET /` of its address
  on Weft's domain (`https://<project>.<platform domain>/`), as a visitor's browser reaches it, through DNS, TLS,
  the router and the app, with the user agent `Weft-Uptime/1`. It follows no redirect and reads only the answer's
  head, within ten seconds. A project with no production is not checked. A custom domain is not checked: it is
  the customer's DNS, and production answers on Weft's name as well.
- **Through the `UptimeProbe` port.** The real adapter is in `weft-adapter-fetch`, with remote images (decision
  0036): the name is resolved once and only public addresses are connected to, so a check can never be turned on
  the control plane's own network. An operator running everything on one machine sets `WEFT_UPTIME_VIA`
  (`http://127.0.0.1:8080`): every check is sent there instead, with the production name as its host, as
  `curl --resolve` would.
- **Up is any answer under 500**: a page, a redirect, a sign-in for a protected production (decision 0030), a
  404. **Down is no answer**: none within ten seconds, a refused connection, a name that does not resolve, a TLS
  failure, or a 5xx, whether the router's (the app is not answering) or the app's.
- **A frozen production is not woken by its check** (decision 0051): the router answers a request with the
  checker's user agent for a frozen app itself, `200` with `x-weft-frozen: 1`, and counts it as up, since a
  visitor would wake it. Anyone can send that user agent; all it does is leave the app asleep for them. A check
  of an open app goes through to it but is not a visit: it never puts off the app's freeze, or a check a minute
  would keep production awake for good. A router that has just started, before its agent has said what is
  frozen, answers a check `503` rather than guess. Checks are requests like any other in the app's metrics
  (decision 0054): one a minute. (Changed 25 December 2026: a request stays a check whatever the build's routes and
  middleware make of its headers, and a check starts no render of a prerendered page (decision 0148): it is answered with
  the page kept, stale or not, and with none kept it asks the function as itself. The render had only the headers
  `allowHeader` passes, so it woke the app as a visitor does. An agent looks at its apps the same way after it takes a
  release: decision 0069.)
- **Down after two checks in a row fail, up again after one succeeds** (`DOWN_AFTER`), so a blip of one minute is
  not an outage. Each change is written once to the team's activity log ("shop's production is down: 502 from
  https://shop.weft.sh/", "shop's production is back up after 4 minutes"), credited to Weft, and sent as an
  analytics event. That is the alert in v1: the dashboard's Activity tab, `weft activity` and agents read it.
  Mail, a webhook or Slack come later, through a port of their own.
- **Every control plane runs the loop, with no lock between them** (`specs/tla/Uptime.tla`). A project's check for
  a minute is claimed in the store before it is made (an insert-if-absent), so it is made once a minute however
  many control planes run. Its result moves the project's standing with a compare-and-set in the store; a result
  for a minute no newer than the newest one applied is kept as a check and changes nothing, so a late success
  never says production is up after newer checks found it down. A control plane that stops mid-check leaves that
  minute unchecked, which counts as neither.
- **Read with `uptime.get`** (`weft uptime <project>`, the MCP tool `get_uptime`): whether production is up or
  down and since when, the share of the last 24 hours' checks it answered, its outages of the last 30 days, and
  its newest checks, each with what it found (the status and how long it took, or why it failed). The dashboard
  says "Up" or "Down since 14:05" beside the production address on the project's page.
- **Kept**: checks a day (`KEPT_UPTIME_CHECKS`, as metrics), outages 30 days.

## Why

Checking from outside is the only place a check sees what a visitor sees: a server that is up but unreachable, an
expired certificate, a router that lost its routes. The control plane is outside every customer's servers by
design, and the PRD lets it hold "summaries and health". One check a minute is one small request per project,
which an app at rest does not notice; two failures in a row trade a minute of delay for no alert on a single lost
packet. The activity log is already where a team reads what happened to it, with who did it, so an outage is
told where the deploy that caused it is.

## Where this differs from the PRD

The PRD names uptime checks and no more. Telling a person outside Weft (mail, a webhook) is left for later; until
then, an outage is in the activity log and on the project's page, not in an inbox.

## What this leaves for later

- Telling someone outside Weft: mail, a webhook, Slack.
- Checks of a path other than `/`, of custom domains, from more than one place.
- A server going offline told the same way (the PRD's "an offline server raises an alert").

Changed 21 December 2026: a check that takes production down or up is kept only with its entry and its mail, in one
step of the store (`TellsOfUptime`). The standing was moved first and the entry written after, so a store that failed
between them left an outage nobody was told of. A check whose telling fails is lost whole, and the next minute's check
finds the change and tells it.

## Changed 22 December 2026: each team's checks take turns of their own

A production that answers is checked in well under a second; one that does not holds its check for ten. All of them were
under way at once, and one count of 500 for everybody would have let one team's silent productions keep every other
team's waiting, past their minute where there were enough.

- **64 of a team's productions are checked together, and 500 of every team's** (`bins/control-plane/src/uptime.rs`), so a
  team's silent ones are what its own wait for and nobody else's.
- **A check starts only while it can still be kept before the next minute** (the next section says how that is reckoned),
  so a pass always ends before the next is due. Those a minute had no time for come first in the next, and the control
  plane's log says how many there were.

## Changed 27 December 2026: a pass takes two of the database's connections

Each check asked the pool to claim its minute and to keep its result, up to 500 at once. A pass over 30 productions had all
ten connections there are, and with the database 70 ms away an answer of 75 ms then took up to two seconds, once a minute.

- **A pass has two places, each one connection, and one where the control plane may open fewer than ten**
  (`UptimePlaces` in `uptime_places.rs`): what it reads first, each claim, and each keep takes one. None is held while DNS or
  a production is asked, so the checks go on side by side as before. A place is free again once its connection is back in
  the pool (`on_one_connection` in `weft-adapter-postgres`), which is a trip after its last answer.
- **What was found goes before what is still to be claimed.** Places are given in the order asked, and one claim at a time
  asks for one, so a result waits for one claim and never for all that are due.
- **The team that took the least of a pass claims next** (`Line` in `uptime_places.rs`): what its claims and keeps took of
  the places so far, and a whole keep for each check it has under way. In the order asked, 64 silent productions of one
  team came first by name, and telling their outages left 1 of another team's 31 its check in that minute. A team whose
  productions are down now takes what the others leave. Within a team, those the minute before had no time for come first.
- **A check is claimed only while the ten seconds it may take, and then keeping it and all that are under way, fit into
  the pass's 58 seconds.** A keep is reckoned as the longest of this pass, and never as less than one that tells a team,
  which is twelve claims (`TELLING`, held by a test) by what a claim took in this pass. Nobody knows before a check is made
  whether it finds an outage. One that does not fit is not claimed, so another control plane may still take it.
- **A result that would run into the next minute is given up**, which happens only when keeping turns out slower than was
  reckoned. That one check counts as neither, as when a control plane stops in the middle of it, and its production is
  first of its team's in the next minute. A pass that runs over costs every team its next check.
- **How much that is**, measured with the database 70 ms a trip away: some 310 productions a minute that answer, or 90 where
  each is checked for the first time ever, or 50 outages told. At 5 ms, all of 500.
- **The sign that two are too few** is the log's line `no time this minute for some productions: first in the next`, with
  how many. Claiming many minutes in one statement comes before a third place.
