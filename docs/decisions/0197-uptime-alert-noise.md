# 0197: App-level uptime alert noise — delay, deploy pause, mute, burst

Date: 2026-12-21. Status: accepted.

## Question

Decision 0196 stopped server/edge/TLS alert loops, but production uptime mail still fired on short
redeploy blips, sent duplicate or orphan `back up` mails when standing recovered without a mailed
`down`, and dumped many mails when several apps recovered together after a domain cutover. Operators
also asked to choose how long production must stay down before mail, and to pause mail during deploys
and promotions. How do we keep the activity log live without that inbox noise?

## Decision

- **Activity stays at two failed checks; mail waits for a configured delay.** Standing and the activity
  log still mark production down after `DOWN_AFTER` (two) failed checks in a row (0055). The outbox
  row for that entry is due only after continuous downtime of
  `downtime_alert_delay_seconds` from the first failed check of the streak (team default **300**
  seconds / five minutes; per-project nullable override). A recovery inside that window withdraws the
  unsent down row: neither down nor recovery is mailed. Presets on the dashboard: 2, 5, 10, 15 minutes,
  or a custom minute value within one minute to one hour.
- **Pause during deploys and promotions (default on).** `pause_alerts_during_deploy` (team default
  **true**, per-project nullable override) suppresses uptime down/recovery mail while a production
  revision is `Building`, and for `DEPLOY_ALERT_GRACE` (three minutes) after the current production
  revision went Ready (promotion / cutover). Activity still records. When the toggle is off, only the
  downtime delay applies.
- **No uptime mail without a healthy baseline.** Standing tracks `ever_healthy`. Until production has
  answered at least once, a transition to down is logged but not mailed; a later recovery without a
  mailed down is not mailed either.
- **Recovery mail only after a mailed down.** Uptime incidents use `alert_incidents` under
  `uptime:{project}`. A down mail that is actually sent notes the incident; recovery withdraws any
  unsent down row, and enqueues a recovery mail only when an incident was noted for this outage
  (`mailed_at >= since`). One incident never sends more than one down mail and at most one recovery.
  Flap cooldown (`ALERT_FLAP_COOLDOWN`) applies to further down mails for that project.
- **Per-project mute and recovery preference.** `uptime_alerts_enabled` (default on) silences all
  uptime mails for the project; `uptime_recovery_alerts` (default on) still mails downs but skips
  recovery when off.
- **Team defaults, project overrides.** Team alert settings live beside the alert addresses
  (`alerts.settings` get/update). Project fields on `projects.update` / Settings override the delay and
  deploy-pause when set; null/default inherits the team.
- **Burst cap with a digest notice.** Besides the hourly thirty (0100), a team is mailed at most
  `ALERTS_PER_BURST` (ten) alert mails in any rolling `ALERT_BURST_WINDOW` (fifteen minutes). The next
  alert in that window is held; once per window the team gets one digest mail that says further
  alerts were held and remain in the activity log (`alert-burst` incident key).

## Why

- Two one-minute failures remain the right standing signal; five minutes of continuous downtime (or
  the operator's choice) is what deserves mail.
- Orphan recoveries came from mailing `Up` whenever standing recovered, not from whether a `Down`
  mail had gone out for that incident.
- A hard short window stops a multi-app DNS cutover from filling the inbox; the digest keeps the
  signal that something was held.

## Consequences

- `UptimeStanding` gains `ever_healthy`; projects gain mute/recovery and optional delay/pause
  overrides; `team_alert_settings` holds team defaults. Migration `0081_uptime_alert_noise`.
- `Uptime::tell` defers mail like offline debounce (0196), notes/withdraws via `alert_incidents`,
  and respects mute/pause/baseline. `Alerts::mail` notes uptime incidents and enforces the burst
  window with a digest.
- Decision 0055's standing threshold stays two checks; its "that is the alert" mail path is qualified
  by this decision's delay and prefs.
