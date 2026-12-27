# 1459: A move for memory empties no server

Date: 2026-12-27. Status: accepted. Adds to 0071 (moves and drains) and 0257 (an app that needs more memory moves).

## Question

Who drains a server is read from the newest move off it, and a cancelled move ends the drain it was part of (0071). A
move for memory leaves a server that nobody may be draining. What does it say of a drain?

## Decision

- **It never says who drains the server.** The server's row does: who began the drain is written in the step that begins
  it, and gone once the server takes apps again. No other move says it either, since the autoscaler may have relieved the
  server of an app days before a person drains it. Only of a drain that an older control plane began, which writes
  nothing, does the newest move with another cause say it; with none, a person.
- **A person who drains a server that the autoscaler drains takes the drain over**, never the other way: from then on
  pinned productions move too, and nothing of the autoscaler's ends the drain, neither a move it cancelled nor an app it
  may not move.
- **No step goes by a drain it only read.** Who drains the server, and whether it drains at all, may change between a look
  and what follows from it, so the write checks both, under the lock that every change of them takes: a drain begins or
  is taken over only while the server stands as it was seen (a person's looks again, up to eight times; the
  autoscaler's gives up), a drain's move is booked only while the server drains for that cause
  (`MoveStore::book_drain`), and the autoscaler's turn stops only its own.
- **The database forgets who began a drain once it ends**, by a trigger on the server's row. An older control plane, beside
  this one or after a rollback, ends drains without naming who began them, and its next drain would go on as theirs.
- **Cancelled, it stops no drain.** One that began meanwhile goes on, and may book the same app again (`Cancel` in
  `specs/tla/Moves.tla`).
- **The autoscaler begins no drain of a server while an app is leaving it for memory**, until that app runs on its target.
  A server leaves one app at a time, so such a drain could book nothing yet. The step that begins the drain refuses it,
  under the lock that a move is booked under. Taking the drain back afterwards would end the server's spreads for
  nothing, and could undo a drain that a person asked for meanwhile (`specs/tla/WhoDrains.tla`). A person may drain the
  server at any time.
