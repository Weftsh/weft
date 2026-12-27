# `OutageEvents.tla`

## What it models

The event `server.offline`, queued once for each webhook that listens (decision 0236; `servers_offline` in
`bins/control-plane/src/hooks.rs`, `emit_missing` in `crates/application/src/webhooks_deliver.rs`, `missing` and
`enqueue` of both stores): servers going offline while control planes look with no lock between them, each look reading
at once which events the webhook misses and then queueing those one by one, each judged again as the webhook's row is
held; deliveries ending, a person turning the webhook on and off, and looks that end on the way

## What was checked

**Yes**, every CI run that touches a spec: every state of `OutageEventsMC` (14,232 of them: two control planes, three
outages, room for two deliveries, two looks that end on the way), with liveness, deadlock checking on. Five naive
versions must break: queueing what the read found without asking again, not asking again whether there is room, taking
an event whose delivery ended for missing, reading for a webhook that does not listen, and asking about an outage at the
first look alone

## What `OutageEvents` claims

- `QueuedOnce`: however many control planes look, and whatever became of its delivery, an outage's event is queued once for
  a webhook.
- `WithinMost`: no more deliveries wait for a webhook than may.
- `OnlyWhoListens`: a webhook that never listened during an outage is not told of it.
- `QueuedInTheEnd`: an outage is queued for a webhook that goes on listening, though the store failed, a control plane
  stopped or there was no room at first.

The one read says only what to ask for: `enqueue` decides. `OutageEventsMC.must-fail-trusting.cfg` queues what the read
found, and two that read at once both do. `OutageEventsMC.must-fail-roomy.cfg` does not ask again whether there is room.
`OutageEventsMC.must-fail-waiting.cfg` looks only at deliveries that wait, and sends an event again once it was sent.
`OutageEventsMC.must-fail-deaf.cfg` reads for webhooks that are off. `OutageEventsMC.must-fail-once.cfg` has the first look
alone ask, and a store that fails then loses the event for good.

Not modelled: the hour after which an outage is no longer asked about, and an endpoint's oldest ended deliveries being
forgotten past a hundred ("What is left" in decision 0236); a webhook that is removed, whose deliveries go with it; and
more than one webhook, since nothing of one is read for another (the store's contract holds that).
