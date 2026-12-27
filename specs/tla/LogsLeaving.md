# `LogsLeaving.tla`

## What it models

Log lines on their way to PostHog (decision 0262), in either of the control plane's two buffers, which share nothing:
its own lines (`bins/control-plane/src/posthog_logs.rs`) and those from servers
(`bins/control-plane/src/server_lines.rs`). Requests on many threads putting lines in one buffer that never waits, each
that finds it full, or that is not let in because its server is past its limit or no line could be made of it, counted a
step later; one loop sending batches, each tried once, that PostHog takes, refuses or never answers; and the loop
telling of what was dropped, at most once a minute, while requests go on or stop

## What was checked

**Yes**, every CI run that touches a spec: every state of `LogsLeavingMC` (2,589 of them: six lines, a buffer of two,
batches of two), with every line sent or told of. Three naive versions must break: reading the count and setting it to
nothing in two steps, putting the line that tells of it in the buffer too, and telling only as a batch ends

## What `LogsLeaving` claims

It is the model of each of the control plane's two buffers, its own lines' and that of the lines from servers, which have a
loop and a count each and share nothing.

- `EachLineAccounted`: a line a request wrote is on its way, taken by PostHog, or dropped and counted. None goes unseen, and
  nothing is there that no request wrote.
- `OnceAMinute`: standard error is told of dropped lines at most once a minute.
- `EveryLineSettles`: whatever PostHog does, each line ends as taken or told of, and then all is quiet.

A request never waits by how `Write` is made: it can always be taken. So can `NotLetIn`, a line from a server that is dropped
though there may be room: its server is past its limit, or no line could be made of what it sent. It is counted as one that
finds the buffer full is, in one step by the thread that gave it. `LogsLeavingMC.must-fail-clears.cfg` reads the count
and then sets it to nothing: a line dropped in between is never told of, so the code does both in one step.
`LogsLeavingMC.must-fail-echoes.cfg` puts the line that tells of dropped ones in the buffer as any other: a PostHog that is
down makes lines about itself. `LogsLeavingMC.must-fail-batches.cfg` tells only as a batch ends: what was dropped in the
last minute before all went quiet is never told of, so the loop wakes every five seconds with nothing to send too.
