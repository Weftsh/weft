# 0236: Webhooks that hold up nobody else, and are sent once

Date: 2026-12-22. Status: accepted. It changes how decision 0209's outbox is worked, and nothing a receiver checks.

## Question

A team names the addresses its webhooks go to, and every team's deliveries leave through one outbox. What keeps one
team's receivers, or one row nobody can read, from holding up everybody else's deliveries, and what makes an event
arrive though the control plane is told of it twice, or by some way other than a build's report?

## Decision

- **The teams take turns.** A claim takes every team's oldest due delivery before any team's second. All a pass claims
  (20) is POSTed at once, and each one's end is kept as it comes. While passes are full, up to ten follow each other in
  one look, so up to 200 go out in it, and what is still due waits half a minute for the next.
- **What waits is bounded.** 1,000 deliveries wait for one endpoint at most. Past that a test is refused, with why, and
  an event is not queued, which the control plane logs and the webhook tells of: it keeps when the last one was left out,
  and says so for 7 days wherever it is read (issue 1614). It counts none, since some events are asked for again for an
  hour or two and may still be queued once there is room. A team's 20 endpoints are counted in the transaction that adds
  one, so adding many at once never passes the limit.
- **What ended is bounded too.** Each delivery that ends forgets its endpoint's oldest ended ones past 100, and removing
  an endpoint removes them all. So an endpoint keeps 1,100 rows at most, and nothing has to sweep them by age.
- **A row that cannot be read is left out, not fatal.** A list, a claim or an event goes on without it. A claimed
  delivery this release cannot read keeps its lease, for the release that wrote it, and is given up after a day as any
  other. An endpoint that names an event this release does not know listens for the rest.
- **An event has one name.** The message id is made of the event and what it happened to (`msg_deploy_failed_<id>`), and
  an endpoint is queued a message once, judged as its row is locked. A build's report sent again, or a deploy built
  again after its server went quiet, is no second event. A receiver may still be sent one message twice, as Standard
  Webhooks has it, always under the same `webhook-id`.
- **A deploy starts as the first server is handed its build**, whichever server that is: the app's own, or a build
  server or an idle one that makes it ahead (decision 0094). `deploy.started` is queued then, before the build ends. The
  app's server that takes the deploy after it asks for the same event, which is one by its name. A build refused as it is
  claimed never started, and a rebuild or a run is no deploy.
- **Every way a deploy ends is told**: its report, its time limit, its variables not opening, its prebuild failing, and
  its server quiet on every attempt, which the outbox's own loop looks for too, so that a team whose only server is gone
  still hears of it.
- **A build that ended is held until its team is told.** The queue lets go of a deploy's build once its deployment's end
  is kept and its event is queued, whichever way it ended (decision 0040). A control plane that stops anywhere before
  that, or a store that fails, leaves it to the next look, a minute later, and the event's one name makes it one event.
- **A deploy refused is no deploy, and raises no event.** One that loses the race for the last place in its project's
  queue is refused as one that finds the queue full: whoever asked is told in the answer, with why. It never started for
  anyone listening, no `deploy.started` having been sent, and `deploy.failed` is for a deploy that did. The row it leaves
  says it failed, and nothing was built.
- **A server's outage is read from the store**, not passed on by whoever told the team. A failover tells a team its server
  is gone before any look at the servers does, and a control plane may stop between telling the team and queueing the
  event. So after each look, and each failover that told a team, `server.offline` is queued for every server the store
  holds as offline that was told just now or went offline in the last hour. An outage has one id, its server's and when
  the server last called, so asking again queues it once. A webhook added in that hour hears of it too. One read says, for
  every such outage of every team, which webhooks miss it, and only those are queued it, so that a look costs the store no
  more with every agent cut off than with one (`specs/tla/OutageEvents.tla`).
- **The status is the answer.** A receiver that answers 2xx has taken the event, whatever its body does after that. The
  body is never read.
- **A change writes only the fields it names**, so that one person turning a webhook off and another changing its events
  both have their way. A field a request has no use for is refused, not ignored.
- **An address nobody could send to is refused as it is named**: one over 2,048 characters in its path or its query, or
  with a character no request can carry, which any space or control character is, outside ASCII too (issue 1716); the
  name `localhost` and any that ends in `.localhost`, always the machine itself; and a port that is not 1 to 65535. The
  refusal says which it is, and never repeats a username or password. The rule is asked where a person names an address,
  never of one kept before it (`WebhookUrl::parse` and `kept`): a webhook with such an address is listed, changed and
  removed as any other. Whether a request can go there, and to a public address, is judged at each delivery, which is
  sent or says why not.
- **A name that was not found reads as one found at a private address.** A delivery's error is the team's to read, and
  the names on the control plane's own network are not.
- **A server that comes to need attention is told once a turn.** `server.hygiene_alert` goes to the server's own team at
  the first report whose standing is `attention` (decision 0212), and again only after one that was `ok`: a report that
  could not read a check ends no turn. The store keeps since when the server has needed attention, in the report's own
  row, and the turn's id is made of it, so each later report asks again for two hours and queues nothing twice. Version
  drift, which the control plane adds as it lists servers, begins no turn: every release would, and moving the agent is
  Weft's own to do. A server that needs attention as this release arrives is told once, by its next report.
- **An event nothing raises is not offered.** `backup.completed` is refused where a webhook is made, changed or tested,
  with the events it may ask for, and is in no list a person or an agent picks from. A webhook that asked for it before
  is read, listed and changed as any other. It is offered again with whatever first makes a backup.
- **A test sends an event the webhook asked for**: the first of them, unless one is named.

## What is left

- A deploy's event is queued after its end is kept, not in the same transaction: a control plane that stops between the
  two, or a store that fails there, sends it a minute late.
- An outage over before a look could queue its event is not told, as when the store fails for just that long.
- An endpoint sent more than 100 other deliveries while an event is still asked for again may be sent that event again,
  under the same `webhook-id`: the row that says it was queued has been forgotten. `server.offline` is asked for again
  for an hour after its server went offline, `server.hygiene_alert` for two hours after its server came to need
  attention, and `deploy.started` as the app's own server takes a deploy that was built ahead.
- An event the release before this one queued has a random `webhook-id`, which the same event asked for again does not
  match. So a server that went offline in the hour before a control plane is updated to this, and is offline still, is
  sent as `server.offline` once more, under the outage's own id.
- A webhook may name any public host and port, as an uptime check may.
- A rotated secret stops at once. Standard Webhooks allows signing with the old one beside it for a while; that waits
  for someone to ask.
- Everyone on a team sees a webhook's whole address, and some receivers (Slack's) put a token in theirs.

## How it is proved

- The store's contract, run on Postgres and the fake: the teams' turns, a message queued once, the two limits, a change
  that writes only what it names, an endpoint's deliveries gone with it, an address kept before its rule read as it was.
- On Postgres, many connections at once and rows another release wrote (`tests_webhooks.rs`).
- The model of an outage's event (`specs/tla/OutageEvents.tla`), and a look at the servers held to one number of
  statements, however many teams and servers (`LOOPS` in `database_trips_loops_tests.rs`).
- Each way a deploy goes, its build on the app's own server or made ahead, through the agents' own calls: started first
  and once, then one end (`hooks_events_ahead_tests.rs`).
- Each way a deploy ends, a server failed over, and an outage told with its event not queued, through the agents' own
  calls and the loops' own passes (`hooks_events_tests.rs`).
- Every event a webhook may ask for is named in a test beside the place that raises it, and one offered with no such
  place, or raised and not offered, fails it (`hooks_events_tests.rs`). The contract's words and the CLI's are held to the
  same list by tests of theirs, and the dashboard's is generated from it (`WEBHOOK_EVENTS` in `web/sdk`).
