# 0177: A failed server's apps start on the team's other servers

Date: 2026-12-11. Status: accepted. Changes decision 0074's "moving its apps elsewhere is a person's choice, never
Weft's on its own" for a server that has failed, and keeps it for one that is only cut off from the control plane; and
changes decisions 0012 and 0095 for an agent that cannot reach the control plane, which no longer fires crons from
the last routing table it fetched.

## Question

The PRD, among its acceptance criteria (Phase 4): "When a server fails, DNS stops sending traffic to it within seconds
and its replicas restart elsewhere." Until now nothing happened when a server failed. Its team was told once that it
had gone offline (decision 0074). Its apps stayed placed on it and Weft's names kept pointing at it, so its visitors
were sent to a machine that did not answer until a person drained it (decision 0071), and a drain moves an app only
once the server it leaves has handed it over, which a dead server never does.

Decision 0074 kept apps where they were for a good reason: a server whose agent cannot reach the control plane is
often still serving, and moving its apps would take them down to fix nothing. So how does Weft tell a server that has
failed from one that is only cut off? How fast does it act? What happens with two control planes, an app with nowhere
to go, the failed server coming back, and the crons of an app that has moved?

## Decision

- **A server has failed when two things are true.** First, its agent has not called for `FAIL_AFTER`, thirty seconds
  (`crates/domain/src/failover.rs`). A healthy agent calls at least every twenty seconds: its claim is held at most
  that long (`MAX_HOLD_SECONDS`), and while it builds it renews its lease every ten (decision 0074, "What counts as a
  call"). Second, its router does not answer the control plane: a request to its address on port 80, from outside, as
  a visitor's would come, given `CHECK_TIMEOUT` (decision 0055). Any answer counts as an answer, even an error, since
  it is the router that sends it. A server whose agent never said where it is reached has no name pointing at it, so
  it is judged on its agent's silence alone. The request goes only to a public address, as uptime's checks do, or to
  the one `WEFT_UPTIME_VIA` names, for an operator whose control plane and servers share a network: what an agent
  says of its address must not turn the control plane on its own network. A server at any other private address
  has no name pointing at it either, and is judged as one that never said.

  A server whose agent is quiet but whose router answers is cut off, not failed. Decision 0074 still holds for it:
  its apps keep their last state, and its team is told once that it went offline.
- **Its apps start elsewhere, one at a time.** That is every app placed on the server, production and previews. Each
  goes where placement would put it (decision 0024): the team's server with the most free memory that takes its label,
  stands active and whose agent is calling. Each move is one compare-and-set in the store, `MoveStore::fail_over`,
  judged as the store holds things then, not as the control plane read them. It moves the placement only if all of
  these hold:
  - the app is still placed on the failed server;
  - that server's agent has still not called since the cutoff, and the server is not retired;
  - the target stands active, is the same team's, and its agent has called since the cutoff;
  - the target still has room for the app, counting what is placed on it and what booked moves hold there;
  - no move of the app holds room: one booked or staged is cancelled first (below), and its target's room with it.

  The placement then records when it moved. In Postgres this runs under the advisory lock the moves take, in one
  transaction, with the failed server's row locked too: an agent's call takes no advisory lock, so the row lock is
  what makes it land wholly before or after the check. Before any of it, the control plane cancels every move booked
  or staged that leaves or takes the failed server, since neither end can finish it. A drain whose target failed goes
  on to another server; one off the failed server ends with its apps started elsewhere.
- **A move whose target failed after the switch ends with the failover.** Once a move has switched, the app is placed
  on its target, so a target that fails then is the failed server, and the app on it starts elsewhere like any other.
  The move ends in the same compare-and-set, stored as cancelled with why, whether it had switched or started: left
  as it was, it would hold the app, or end "done" saying the app runs on a server that has failed, and the server it
  left would forward to that server. Its entry says so before the app's own: "stopped moving shop's production from
  srv_a to srv_b" (detail: "srv_b failed: …"). The server it left forwards nothing more for it, except a production's
  custom domains on its address, which it sends on to wherever production runs now, as after a move that ended
  (decision 0071). Ending a move this way is the failover's alone: no report or step of the moves loop can.
- **A production that a custom domain reaches by the failed server's address starts elsewhere too.** It cannot serve
  where it is. Only the domain's owner can point the domain at the new server, so the entry for that app says which
  record to point where, as a drain's does (decision 0071).
- **The names follow at once.** A failover announces a change for the team, which starts a DNS pass at once (rather
  than within its thirty seconds) and wakes the team's held claims. So the target's agent takes the app straight
  away. It gets the app's build from the team's bucket, or builds it again from the same commit (decisions 0036 and
  0039), and its router serves it. The record changes within seconds of the judgement. Resolvers that kept the old
  answer follow within the record's minute (`RECORD_TTL_SECONDS`). From the moment the server stops answering, its
  visitors reach the app elsewhere in about a minute and a half at most: half a minute to judge, at most ten seconds
  for the next pass, and a minute of resolvers.
- **Every control plane looks every ten seconds, but not in its first minute.** The pass needs no lock between
  control planes, since the store decides. A control plane that has just started fails nothing over for a minute.
  After an outage of every control plane, every agent has been quiet, and in that minute each one that can call has
  called. Without the wait, the first pass after an outage would read every server as failed. The router probe
  would still save most of them, but not one whose router happened to be restarting.
- **Each move is told once.** Each failover writes one entry to the team's activity log, by "weft", from the control
  plane whose compare-and-set took. For example: "started shop's production again on srv_b: srv_a stopped answering"
  (detail: "its agent has not called for 34 s and its router was not reached: no answer within 10 s"). It also sends an `app_failed_over`
  analytics event. The offline entry (decision 0074) says what became of its apps: "any apps it ran were started again
  on the team's other servers", or "its apps stay on it until it is back, or until another of the team's servers takes
  them". A server whose router still answers keeps the words it had: "its apps keep serving as they were".
- **The pass whose move took tells the team the server went offline, then and there** (11 December 2026). The offline
  look waits for a minute without a call; a failover judges at half a minute. Flow 176 (`docs/e2e.md`) found a server
  failed over at 37 s quiet whose agent called again at 77 s: no look ever found it a minute quiet, so its team was
  never told it went offline, nor mailed. Now the control plane whose move or dropped spread took asks the store to
  mark the server offline as of the last call it judged by (`ServerStore::failed`, a compare-and-set on
  `offline_since`, taken only when no look or other pass marked it first), and writes "srv_a went offline and its
  router was not reached: any apps it ran were started again on the team's other servers" as an alert, mailed as the
  look's is (decision 0100), with the `server_offline` event. A pass that moved nothing, an app having nowhere to go,
  tells nothing: the look tells it at its minute, with its apps waiting. The server is told back only once its agent
  has called since it was marked, never at the next look while it is still quiet, and how long it was gone is said in
  seconds under a minute ("srv_a is back online after 40 s"). `specs/tla/ServerOffline.tla` holds both: `FailureTold`
  (a failover's server is told offline in the end) and `NeverWrong` (never told back while its agent is quiet).
- **An app with nowhere to go stays.** With no server of the team fit for it, the app stays placed on the failed
  server and counts as waiting for a server. Where the team has connected a cloud, the autoscaler adds one (decision
  0025), and the next pass starts the app there. The offline entry says the app waits.
- **A failed server that comes back finds its apps gone.** Its agent's next routing table no longer places them on it,
  so it stops them, as it stops any app placed elsewhere. Its router answers a visitor whose resolver still holds the
  old address as for any name it does not route, until that resolver asks again. What an app wrote to its own folder
  on the failed server stays there: the dashboard already warns that such data is kept nowhere else (decision 0082).
- **Crons fire only from a routing table fetched in the same check: late rather than twice.** Until now an agent that
  could not reach the control plane fired crons from the last table it had (decision 0012), which was safe because
  production never moved while the control plane was out of reach. Now it can move while one server is cut off, and
  that server would go on firing its old apps' crons beside the server that runs them now, for as long as it stayed
  cut off. An agent now fires a production's crons, path or command (decision 0095), only when the table it fetched
  for that check places the production on its own server. When it cannot fetch one, it fires none and leaves its
  watermark where it was, so the next check that fetches a table covers the minutes it missed and calls each cron
  due in them once, as a server that was down does when it is back (decision 0012). While the control plane is down,
  crons are called late, once it is back, rather than on time; a server that was cut off and whose apps moved calls
  none of theirs. Background jobs need nothing: each delivery is claimed from the control plane under a lease
  (decision 0057).
- **Two copies may run for a while.** A server that cannot reach the control plane, and whose router nobody can reach
  either, may still be running its apps' processes, workers included. Nothing can stop them from outside. Its agent
  stops them once it reaches the control plane again.

`specs/tla/ServerFailover.tla` models it: two control planes, server A holding both apps, B and C with room for one
each. A's agent dies or is cut off and comes back, its router stops and answers again, and every control plane may go
down. TLC holds these claims:

- `NeverRoomExceeded`: no server holds more than it has room for.
- `NeverWhileCalling`: no app is failed over off a server whose agent the store holds as calling.
- `NeverAfterAnOutage`: no app is failed over off a server that was quiet only because the control planes were down.
- `OnceEach`: an app is moved off A once at most.
- `NoDoubleCron`: no two servers fire an app's crons at the same moment.
- `OffAInTheEnd`: once A stays dead with its router silent, every app ends up off it.

`specs/tla/Moves.tla` models a move caught by a failure (`MovesFailMC`): either end may die at any step of it, and the
failover takes the app off wherever it is placed. TLC holds that the move's phase follows the placement
(`PhaseFollowsPlacement`), that a cancelled move's app runs on a live server or moves on (`RunsAgain`), and that the
app ends on a live server whatever dies (`AppRecovers`). Three naive versions must break: `blocked`, the store refusing
an app whose move has switched, as it first did; `unended`, the failover moving the app and leaving its move switched;
and `uncancelled`, nothing cancelling a booked move whose ends died.

Five naive versions must break:

- `stale`: the store takes the plane's read of who is quiet.
- `unlocked`: the store does not check where the app is.
- `roomless`: the store does not count room again.
- `lasttable`: a cut-off agent fires from its last table.
- `nograce`: a control plane fails over as soon as it is back.

## Consequences

- Decision 0074 holds only for a server that is cut off: its apps keep their last state. A failed server's apps start
  elsewhere.
- What a server said of its apps (decision 0097) counts only until its agent has been quiet as long as a failover
  waits: past that its apps may run elsewhere, so the servers list, the deployments and the dashboard show nothing of
  its word, though it reads online until a minute has passed. Before, it counted until the server read offline, and
  for that half minute a deployment could say its app ran on the server that had failed.
- `MoveStore` gains `fail_over`. No column is added: a failover moves a placement and records when.
- A move ended by a failure is stored as `cancelled`, a phase every release reads, so going back a release needs
  nothing (decision 0175). A cancelled move now may have switched: a production's custom domains linger on the server
  it left after one, as after a move that ended.
- Crons no longer run on time while a server's agent cannot reach the control plane, whether the control plane is
  down or the server is cut off: each missed one is called once when the agent reaches it again, if the app is still
  placed on that server. Before, they ran on time from the last table, which a failover would make wrong.
- A team with one server, or with no room on its others, gains nothing until the autoscaler adds a server or a person
  does.
- Replicas of one app across servers, and routers sending requests between servers, are Phase 4's other half. They
  are not part of this decision.

## Changed 21 December 2026: quiet servers are asked side by side

The pass asked each quiet server's router in turn, waiting up to ten seconds for each, and stopped at the first
error. A team with thirty servers that had gone quiet, or thirty addresses that never answer, put five minutes before
everyone else's failover, on a platform that promises seconds.

- The quiet servers' routers are asked side by side, 256 at most at a time: one of each team's before a second of any.
- Each one's answer is acted on as it comes, one server at a time, while the rest are still being asked, and what moved
  is announced there and then, so a team's failed server waits for no other team's silent ones (22 December 2026: until
  then nothing was done before every router had been asked, which made the order of asking count for nothing past 256).
  A server that fails while a pass is under way is looked at in the next, ten seconds after this one ends, and a pass
  lasts ten seconds for every 256 silent servers. `specs/tla/ServerFailover.tla` needed no change: in it a control plane
  chooses any app of any server it read as failed, in any order, and anything may happen before the store is asked.
- An error in one server's failover is kept and said in the log, and the pass goes on to the next server. What had
  already moved is announced whatever came after.
- `offline.rs`, which tells a team its server is offline (decision 0074), goes on past one team's error the same way.
