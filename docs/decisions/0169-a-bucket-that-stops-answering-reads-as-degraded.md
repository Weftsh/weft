# 0169: A bucket that stops answering reads as degraded

Date: 2026-12-10. Status: accepted.

## Question

The PRD's risk table answers "S3 unreachable" with three things: a credential test on save, a fallback to the
server's own disk, and "degraded state shown in dashboard". The first two are built (decision 0046: the test on
connect; decision 0046 and `keeping`: a build the bucket does not take waits on the server's disk and is sent again
each minute). Nothing said the bucket was away: a team saw its builds kept on one server and nowhere else, its
caches not shared and its moves building again, and nothing told it why. Who can tell that a bucket does not
answer, and where is it shown?

## Decision

- **The servers say it, not the control plane.** The bucket matters to the servers: they keep builds and caches in
  it and take them from it. The control plane only signs URLs, and its own reach says nothing of theirs (a server
  can be cut off from the bucket while the control plane reaches it, and the other way round). So each agent
  watches its own calls to the bucket, by what they ask of it (write, read, delete, list): one that fails marks
  that kind away, with why, until one of the same kind is answered. A read answered says nothing of writes, so a
  policy that refuses only writes does not come and go each minute. While any kind is away the agent tries it
  again once a minute (writing a probe of its own under `cache/`, reading it back, deleting it and listing where it
  was), so the bucket reads as back without waiting for a build to send: within about 80 s of its coming back, a
  minute for the next try and at most one held claim (`MAX_HOLD_SECONDS`, 20 s) for the agent to say so. A hand run
  on moto read 70 s.
- **Said on every call, timed by the control plane.** The agent says why the bucket does not answer on each claim
  while it is so (`bucket_away`), as it says its router is down. The server store keeps when its first call said
  so, by the control plane's clock, while the calls go on saying it, and clears it on the first call that does
  not: an agent's clock is never trusted with a time a person reads. An agent that restarts says nothing until it
  next fails to reach the bucket. Another bucket, or another key for it, is watched afresh: what was refused before
  says nothing of it, and `storage.connect`, which has just checked it, names no server it does not answer.
- **Shown where the bucket is.** `weft storage show` (and the `show_storage` tool, and the dashboard's bucket on
  the Servers page) says the bucket is degraded and names each server it has not answered, since when and why.
  Only servers that are online count: an offline server's last word is old, and its going offline is told on its
  own (decision 0074). Diagnose says it of the one server.
- **Nothing else changes.** A degraded bucket stops nothing: builds wait on the disk and are sent once it answers,
  a server that lacks a build builds it again from its commit, and caches stay on the server. The reason is the
  bucket's own words as the S3 adapter names them (the permission refused, or S3's status and message), never its
  secret, cut to 300 characters by the control plane.

## Consequences

- One more field on an agent's call, read only while the bucket is away; no new loop in the control plane and no
  request of its own to the bucket.
- A bucket refusing one operation (a policy that lost `s3:PutObject`) reads as degraded as surely as one that is
  down: either way the servers cannot keep what they make there, and the reason says which.

## Tested

- `server_store_contract!`: the time a server's bucket went away is kept while its agent says so, and cleared when
  it stops (the in-memory store and Postgres).
- The agent's `bucket_watch` tests: a refused write marks the bucket away until a write is answered, and a read
  answered says nothing of writes; each reason is said once, and one cause once with every kind of call it stopped
  ("could not write, read or list: ..."); it is tried again once a minute and only while away;
  another bucket or key is watched afresh; the probe tries every kind of call and leaves nothing behind.
- `agent_report`: why the bucket does not answer is kept as the agent said it, cut to 300 characters on a
  character's edge.
- `storage.feature`, "A bucket that stops answering a server reads as degraded, until it answers again": the real
  agent, control plane and CLI over a bucket whose policy refuses writes; `weft storage show` and `weft servers
  diagnose` say so, and stop once the policy allows writes again and a minute has passed.
- By hand (`docs/e2e.md`, flow 157): the real binaries with moto as the bucket, stopped and started again; the notice
  within a second of the first refused call, the same through `weft mcp`, and gone 70 s after the bucket was back.
- `dashboard/storage.feature`, "A bucket that stops answering a server says so above it, until the server finds it
  answering again": the Servers page, against the real control plane, names the server and why above the bucket, axe
  finds nothing at desktop and phone widths, and the notice goes once the server says the bucket answers.
- By hand (`docs/e2e.md`, flow 158): the same outage read on the Servers page at 1280 and 390 px, and gone once the
  bucket answered again.
