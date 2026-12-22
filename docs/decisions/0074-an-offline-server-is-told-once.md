# 0074: An offline server is told once, and its apps keep their last state

Date: 2026-12-05. Status: accepted; changed by decision 0177 for a server that has failed (its agent quiet and its router
not answering): its apps start on the team's other servers.

## Question

The PRD, on servers: "Agents heartbeat; an offline server raises an alert while its apps keep their last state." Until
now a server whose agent stopped calling read as offline on the Servers page and in `weft servers list` (it is offline
once its agent has gone sixty seconds without a claim, `OFFLINE_AFTER`, decision 0043), and nothing else happened:
nobody was told, and nothing said what being offline meant for its apps. Who is told, how often, by whom, and what
happens to the apps?

## Decision

- **The team is told twice: once when a server goes offline, and once when it is back.** Both are entries in the
  team's activity log, by "weft", as uptime's are (decision 0055): "srv_a went offline: its apps keep serving as they
  were, and deploys to it wait until it is back" (detail: "its agent has not called for N minutes"), and "srv_a is
  back online after N minutes" (detail: "its agent is calling again"). The activity log is the alert in v1, as it is
  for uptime and the server limit (decision 0073). Each also sends an analytics event, `server_offline` or
  `server_back`, by team.
- **Its apps keep their last state.** Going offline changes nothing a server runs or answers for: its placements stay,
  Weft's names keep pointing at it, its router keeps serving what it served, and its agent, when it can reach the
  control plane again, carries on from where it was. A deploy placed on it waits in the queue until it is back, as it
  always has (decision 0024). Moving its apps elsewhere is a person's choice (`weft servers drain`, decision 0071),
  never Weft's on its own: a server that cannot reach the control plane is often still serving, and moving apps off
  one that is would take them down to fix nothing. The Servers page says so under an offline server: "Its apps keep
  serving as they were; deploys to it wait until it is back."
- **Once each way, whatever the number of control planes.** Every control plane looks at the team's servers every
  half minute. Which of them tells the team is decided by the store, in one compare-and-set on the server's
  `offline_since`: set from empty to the agent's last call, only while that call is older than `OFFLINE_AFTER` as the
  store holds it; cleared, only while the last call is newer than that. Only the control plane whose change took
  writes the entry. `specs/tla/ServerOffline.tla` holds it: `OnceEach` (never told twice the same way in a row) and
  `NeverWrong` (never told it went offline while its agent was calling, nor back while it was not), with
  `ToldInTheEnd`; its `must-fail-unlocked` config (look, then write) tells twice, and `must-fail-stale` (judged by
  a last call read before the change) tells wrongly.
- **A retired server is never told about.** One being removed (decisions 0038 and 0063) is quiet because it is meant
  to be.
- **A control plane that stops between the store's change and the entry loses that one entry**, as uptime's can
  (decision 0055): the server's standing on the Servers page and in `weft servers list` stays right, since it is read
  from the last call, not from the log.

## Consequences

- A team learns of an offline server from the activity log, the dashboard and the CLI, without watching the Servers
  page; a notification by email or chat comes with notifications, not in v1.
- `servers` gets one column, `offline_since` (migration 0044), which only the offline loop writes. Since 11
  December 2026 the failover pass writes it too, for a server whose apps it started elsewhere, and a server is told
  back only once its agent has called since `offline_since` (decision 0177).
- **What counts as a call** (11 December 2026): every claim, and every renewal of a job's lease. An agent runs a
  job on its claiming thread, so it claims nothing until the job ends, and renews the lease every ten seconds with the
  same hello a claim sends. Until then only claims counted, so a server in the middle of a build longer than a minute
  read offline and its team was told it had gone (e2e flow 166).
- **One team's error does not end the look** (21 December 2026): what could not be told is said in the control plane's
  log, and every other team is told as it should be. Each team is told once its own server's router has answered or been
  given up on, whichever others are still being asked (decision 0177).

Changed 21 December 2026: the compare-and-set and the entry it lets a control plane write are one step of the store
(`TellsOfServers`), with the alert's place in the outbox. They were two, the change first: a store that failed between
them, or a control plane that stopped, left a server marked as told with nothing in the log and no mail, and every later
look found it told already. A look whose store fails now leaves the server as it was, and the next look tells of it.
