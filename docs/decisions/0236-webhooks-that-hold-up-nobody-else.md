# 0236: Webhooks that hold up nobody else, and are sent once

Date: 2026-12-22. Status: accepted. It changes how decision 0209's outbox is worked, and nothing a receiver checks.

## Question

A team names the addresses its webhooks go to, and every team's deliveries leave through one outbox. What keeps one
team's receivers, or one row nobody can read, from holding up everybody else's deliveries, and what makes an event
arrive though the control plane is told of it twice, or by some way other than a build's report?

## Decision

- **The teams take turns.** A claim takes every team's oldest due delivery before any team's second. All a pass claims
  (20) is POSTed at once, and each one's end is kept as it comes. While passes are full, up to ten follow each other in
  one look, so what is due goes out in that look.
- **What waits is bounded.** 1,000 deliveries wait for one endpoint at most. Past that a test is refused, with why, and
  an event is not queued, which the control plane logs. A team's 20 endpoints are counted in the transaction that adds
  one, so adding many at once never passes the limit.
- **A row that cannot be read is left out, not fatal.** A list, a claim or an event goes on without it. A claimed
  delivery this release cannot read keeps its lease, for the release that wrote it, and is given up after a day as any
  other. An endpoint that names an event this release does not know listens for the rest.
- **An event has one name.** The message id is made of the event and what it happened to (`msg_deploy_failed_<id>`), and
  an endpoint is queued a message once, judged as its row is locked. A build's report sent again, or a deploy built
  again after its server went quiet, is no second event. A receiver may still be sent one message twice, as Standard
  Webhooks has it, always under the same `webhook-id`.
- **Every way a deploy ends is told**: its report, its time limit, its variables not opening, its prebuild failing, and
  its server quiet on every attempt, which the outbox's own loop looks for too, so that a team whose only server is gone
  still hears of it.
- **The status is the answer.** A receiver that answers 2xx has taken the event, whatever its body does after that. The
  body is never read.
- **A change writes only the fields it names**, so that one person turning a webhook off and another changing its events
  both have their way. A field a request has no use for is refused, not ignored.
- **An address nobody could send to is refused as it is named**: one over 2,048 characters in its path or its query, or
  with a character no request can carry. A refusal never repeats a username or password.
- **A name that was not found reads as one found at a private address.** A delivery's error is the team's to read, and
  the names on the control plane's own network are not.
- **An event nothing raises is said not to be sent yet**: `server.hygiene_alert` and `backup.completed` can be named, and
  tested with, and the CLI, the API and the dashboard say so beside them.

## What is left

- An event is queued after what it tells of is kept, not in the same transaction: a control plane that stops between
  the two, or a store that fails there, loses the event unless the agent's report is sent again.
- A webhook may name any public host and port, as an uptime check may.
- A rotated secret stops at once. Standard Webhooks allows signing with the old one beside it for a while; that waits
  for someone to ask.
- Everyone on a team sees a webhook's whole address, and some receivers (Slack's) put a token in theirs.

## How it is proved

- The store's contract, run on Postgres and the fake: the teams' turns, a message queued once, the two limits, a change
  that writes only what it names, an endpoint's deliveries gone with it.
- On Postgres, many connections at once and rows another release wrote (`tests_webhooks.rs`).
- Each way a deploy ends, through the agents' own calls (`hooks_events_tests.rs`).
- A test reads which events the control plane raises and holds the list of those not sent yet to it.
