# 1416: What agents report has the claims' connections, and the loops' while those are idle

Date: 2026-12-28. Status: accepted. It amends 0043, 0244, 1288 and 1412. Issue #1416.

## Question

Since 1412 agents' claims have two in five connections at most. What else a server repeats still took any: the routing table,
apps' states, metrics, disk, log lines, hygiene, gone builds, the bucket and Weft's own lines. Whose share are they in?

## Decision

- **The claims' share** (`REPORTS` in `claim_places.rs`). One of their own would have to come out of the one connection of
  ten that is left to a page.
- **And one of the loops' two places (1288) where that is free sooner.** The loops leave them idle most of the time, and four
  connections do not carry a hundred servers' claims and reports. A loop that wants its place waits behind what a report
  asks in a row, under a second at 70 ms a trip, and behind one more report. The uptime checks lend none: they have a
  minute. So agents and loops together have no more than before, and one connection stays left to a page.
- **One new report is in line beside one new claim** (`Places::for_another_kind`). Through one door each would wait for all
  of the other; past the door, a hundred servers that print something every second would keep every claim out
  (`ClaimPlacesReportMC`, `specs/tla/ClaimPlaces.tla`).
- **A call has no place while its body is on its way** (`Arriving`), a claim neither. The key is checked first, so a server
  that never sent the rest would have kept a place for good.
- **What a call asks in a row it asks on one connection**, as a claim does: apps' states cost 13 trips and not 17, metrics
  and disk 9 and not 12.
- **Every route of `AGENT_ROUTES` is in the share, or in `NOT_REPEATED` with its reason**: a build's lease and report, a
  delivery, a seal. A person mostly waits for those, and they take any connection.
- **Metrics, disk and apps' states with a server's own key are a sign of it, as its claim is**
  (`SIGNS_OF_ITS_SERVER`), written with the key's check, no trip more. The claim comes after them, and with the share full
  that was past the minute after which a server reads offline. Log lines are none: an agent that cannot take its table sends
  those too.

## Measured

Flow 210, `50 50 apart`: two teams of 50 servers, ten connections, 70 ms a trip, a build waiting in each team, a release in
stages. From 40 seconds after a start, for a minute. "Offline" counts servers of one team's fifty.

| | Before | In the claims' share alone | With the loops' |
| --- | --- | --- | --- |
| `projects.list`, middle and highest | 159, 481 ms | 158, 292 ms | 156, 208 ms |
| `servers.list` | 212, 587 ms | 156, 358 ms | 154, 298 ms |
| A report, middle and highest | 1.1, 1.8 s | 6.7, 10.2 s | 5.6, 6.8 s |
| Read offline just after the start | 0 | 19 and 23 | 0 |

With every app visited and printing (`busy`), more than ten connections carry: `projects.list` 719, 1,638 ms before and
284, 460 since; `servers.list` 783, 1,911 and 294, 612; read offline just after the start 2 and 5, and in the claims' share
alone 44, for longer. With thirty connections 155, 158 ms and none.

`busy`, three minutes, readings of a server as offline after the first: at 70 ms a trip 58 before and 30 since; at 100 ms
372 before, 118 since, and 1,470 with the claim as the only sign.

## What is accepted

- A report is answered some seconds late with the share full. An agent waits 50 seconds for it, but 10 for a batch of
  Weft's own lines, which it then drops, as it does whenever it is not answered (0939).
- More servers than the connections carry, or busy ones, still read offline at moments, before pages slow down: they want
  more connections.
- A server whose claims fail while its reports are taken reads online.
- An agent on the operator's token (`WEFT_AGENT_TOKEN`, started by hand) gives no sign with its reports, only with its
  claim: its server can read offline while reports wait more than a minute.
