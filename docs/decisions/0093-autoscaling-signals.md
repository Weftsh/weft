# 0093: The autoscaler reads each server's load, forecasts it, and keeps a warm spare

Date: 2026-12-06. Status: accepted.

## Question

The PRD, "Autoscaling":

- "Load signals. Request rate and latency at the router, CPU, memory, and apps waiting for placement, per pool."
- "Sustained pressure, or a forecast from the recent trend, creates a server ... Warm spare capacity is kept so a
  spike lands on headroom, not on a booting server."
- "Level 2, servers. When a server crosses its threshold, the autoscaler adds a server. In v1 whole apps move to it."
- "Thresholds, cooldowns and spare-capacity size are tuned from load tests in Phase 3."

Decision 0025 weighed only the memory apps set aside and apps waiting for a server, and left the forecast, the warm
spare, request rate, latency and CPU for later. What does the autoscaler read, when is a server under pressure, what
does it do about it, and how does scaling in stay quiet?

## Decision

- **What it reads.** On each look (every half minute, decision 0025) the autoscaler reads the team's last 15 whole
  minutes of metrics, which agents already send (decision 0054). For each app it reads the requests the router
  answered and how long 95 in 100 took (p95). For each server it reads the CPU time its apps used. The CPU is a share
  of the server's processors, which each agent now reports every time it calls. An app's own minutes are summed
  wherever it ran, so an app that moved or was deployed again is one line. Memory set aside and apps waiting are read
  as before.
- **A server is busy** when it runs two or more apps, one of which may move, and one of these holds:
  - **CPU**: in each of the last 3 minutes its apps used more than 80% of its processors (the high watermark).
  - **Latency**: one of its apps answered slower as it was asked more. In each of the last 3 minutes its p95 was at
    least twice its median over the minutes before, and no faster than 200 ms, while its requests were at least half
    as many again as their median then.
  - **Forecast**: at the rate its apps' requests are rising, their CPU would pass 80% of the processors within
    10 minutes. That is about how long a new server takes to boot, install Weft and take its first app. Each app's
    requests are fitted to a straight line (least squares), and its CPU is assumed to follow its requests. The fit is
    over all 15 minutes and over the later half, and the smaller of the two is used, so a step that has levelled off is
    not read as a climb. An app that was asked nothing in some of those minutes is not forecast.

  One app that fills its server is not counted. In v1 an app runs on one server, and each app is held to its own CPU
  limit, so another server would not help it: making room for it there is the replicas' work (decision 0035). The
  same goes for a server whose apps all stay where they are: productions that a custom domain reaches by the server's
  address (decision 0071).
- **What it does about a busy server.** It looks for a quiet active server with room: one running no app, or whose apps
  used no more than 30% of its processors in each of the last 3 minutes (the low watermark). If there is one, one app
  moves there, as a drain's apps do (decision 0071): booked by compare-and-set onto an active server, zero downtime, the
  activity log saying why. The app moved is the one answering slower when latency is the reason, and otherwise the one
  using the most CPU. If no quiet server has room, a server is added, as for memory, and the next look moves the app to
  it once it has called in. If the account is at its limit, it holds and says so.
- **The warm spare**: some active server always keeps room for one more production app (512 MB), so the next deploy
  lands on headroom rather than waiting for a server to boot. When none has it, a server is added.
- **Scaling in stays quiet.** A server is drained only when, beyond decision 0025's memory checks:
  - the active servers' apps used no more than 30% of their processors over the last 3 minutes;
  - the rest could take the drained server's CPU and stay within 80% of theirs;
  - after its apps move, a server still has room for one more production app.

  No server is drained while one is busy. Where a server's processors or its apps' CPU are not known, memory alone
  decides, as before.
- **The numbers** live in one place, `ScalingPolicy`'s defaults: the watermarks (80% and 30%), the 5-minute
  cooldown, 3 minutes in a row, a 15-minute window, a 10-minute forecast, 200 ms and the 512 MB spare. They are
  tuned from load tests in Phase 3, as the PRD says. Moving an app counts as an action for the cooldown, like adding,
  draining or removing a server.
- **The activity log** gives the figures for each action. For example: "srv_a's apps used 85%, 90% and 95% of its 2
  processors in the last 3 minutes, above 80%; srv_b is quiet and has room for it". Or: "no active server has room
  for another production app (512 MB)".
- **The model.** `Autoscaler.tla` adds the move off a busy server to the decisions two instances make and apply
  later, re-checked when applied: the target still stands active and the app is still on the busy server. A version
  that skips the re-check must break. Its app lands on a server another instance drained and destroyed meanwhile.

## Why

- Memory set aside measures what apps may use, not what they do. Three busy apps on one server can starve each other
  well inside their reservations, and only CPU and how long answers take show it.
- Most of the signals already reach the control plane every minute for `weft metrics`. Reading them costs one query
  per look, and nothing new on the server but its processor count.
- Weighing each app's own trend, rather than each server's, keeps moves and deploys from looking like surges. A
  server that just took an app would otherwise read as rising and set off another move or another server.
- Moving one app to a quiet server is cheaper and faster than adding a server. Adding a server and then moving an app
  to it is what the PRD's level 2 says v1 does.

## Consequences

- Each agent reports its processors (`cpus`) every time it calls, and each server record keeps them (migration 54).
- The metric store reads several projects' minutes at once, for the autoscaler.
- A team can see the autoscaler move an app it did not drain, with the reason in the activity log. Like a drain's
  moves, it never moves a production a custom domain pins.
- A pool that was steady with little room to spare now adds a server for the warm spare.
- Replicas across servers (Phase 4) will let one app that fills a server spread out. Until then such an app is left to
  its server's replicas.

## Changed 22 December 2026: an app moves only to a server labelled for it

The quiet server an app moves to off a busy one must take the app's kind, as placing a new app asks (decision 0024):
production goes to a server labelled `prod`, previews to one labelled `preview`, and nothing to one labelled `build`
alone. Before, any quiet server with room was chosen, so a production could land on a server its team keeps for previews
or for builds.

- **Who is asked.** The policy chooses among the quiet servers that take the app, and its re-check when a decision is
  applied reads the labels again. The store's booking of a move does too, a drain's as well as the autoscaler's, and a
  person's change of the labels takes the same lock. So a label changed between the look and the booking counts: nothing
  is booked, and the next look chooses again.
- **With no such server quiet and with room**, a server is added, or the autoscaler holds at the account's limit, as when
  no server is quiet. A new server takes every kind until its team labels it. The activity log says "no quiet server that
  takes one of its apps has room for it".
- **An app already on a server stays** when the labels change (decision 0024), also one whose move there is booked.
- **The model.** In `Autoscaler.tla` each server takes some kinds of app and a person may change which at any time; no move
  lands its app on a server that does not take its kind at that moment. A version that re-checks everything but the label must
  break.

## Changed 24 December 2026: an app stays on the one server that has its build

An app deployed from a folder, in a team with no bucket, has its only build on the server it runs on (decision 0071). The
autoscaler chose it all the same, was refused as it booked the move, and chose it again at the next look, so a busy server
got no relief and a quiet one was never removed. It now treats such an app as it does a production that a custom domain
pins:

- **A busy server** gives up its next busiest app. One whose apps all stay is not busy, and no server is added for it.
- **A quiet server** Weft made that runs one is not drained. Another that may go goes in its place. The team goes on paying
  for the server that is kept, until it connects a bucket and deploys the app again, or deploys it from its repository.
- **The activity log** says nothing of it at a look, as of a pinned production. It says why only where an app came from a
  folder between a decision and its drain.
- **Who is asked.** Each look reads what the team's own placed projects serve, in two reads for them all (decision 0162), and
  nothing with a bucket. A bucket connection that cannot be read counts as no bucket for that look.
- **The model.** In `Autoscaler.tla` an app may come to have its only build where it runs at any time. It is never moved and
  its server never drained. A version that re-checks everything but this must break.
