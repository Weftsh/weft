# 0196: Alert email fatigue — debounce, coalesce, planned upgrades, ACME grace

Date: 2026-12-21. Status: accepted.

## Question

Operators got a mail for every short blip: a server quiet for a minute (including a planned `weft-agent`
upgrade), often two mails when that server also held the edge standby, another pair when it came back, and a
`production is down` mail while ACME was still issuing TLS on a brand-new deploy. How do we keep the activity
log live without spamming the outbox?

## Decision

- **Activity stays at one minute; mail waits four.** The dashboard and `weft activity` still mark a server
  offline after `OFFLINE_AFTER` (one minute without a call). The outbox row for that entry is due only after
  `OFFLINE_ALERT_AFTER` (four minutes) of sustained quiet from the last call. A recovery inside that window
  withdraws the unsent offline row: neither offline nor recovery is mailed.
- **Planned agent upgrades suppress connection mails.** While a server is in the current rollout's `taken`
  map with `health: None` (it took a release and has not reported healthy yet), and that take is younger than
  `PLANNED_MAINTENANCE_GRACE` (three minutes), offline and edge-standby connection mails are not enqueued.
  The activity log still records the offline/back entries.
- **Offline and lost edge standby coalesce.** When the offline server is the team's edge holder with no
  standby, or its standby, the deferred mail's subject and body join both facts in one incident. Recovery
  joins "back online" with a restored standby the same way. The edge alert is not a separate outbox row.
- **Flap cooldown.** Once a connection incident for a server has been mailed, `alert_incidents` remembers it
  for `ALERT_FLAP_COOLDOWN` (twenty minutes). Further offline/recovery enqueues for that server are skipped
  until the cooldown ends. The hourly cap (decision 0100) remains.
- **First-deploy ACME TLS grace.** When production goes down for a TLS/certificate reason on a project whose
  production alias has never pointed elsewhere (`previous` empty, first ready revision), the activity entry is
  written at once and the outbox row is due `ACME_TLS_GRACE` (three minutes) after the first failed check of
  that streak. A recovery before then withdraws the unsent down mail (and skips the recovery mail). Plain
  refused connections and later deploys alert as before.

## Why

- A one-minute offline marker is what operators want on the live screen; four minutes matches a short upgrade
  or network blip without waiting a full five.
- Coalescing cuts two-to-four mails per blip to one each way when edge is involved.
- ACME on a first host commonly takes one to two minutes; mailing "production is down" for "no certificate yet"
  in that window is noise, not signal.

## Consequences

- `AlertStore` gains `enqueue_alert`, `withdraw_unsent`, `note_incident` and `last_incident`; Postgres keeps
  `alert_incidents`. Offline and failover share `connection_alerts`. Features that expect an offline mail after
  two minutes wait until the debounce is due.

Changed 21 December 2026: `enqueue_alert` and `withdraw_unsent` are gone from `AlertStore`. An alert that waits, or that
is taken back, is said in the word its change is made with (`Mail` in `crates/ports/src/tells.rs`), and the store writes
the change, the entry and the outbox in one step, both here and for uptime (decision 0197).
