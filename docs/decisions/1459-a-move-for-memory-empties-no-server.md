# 1459: A move for memory empties no server

Date: 2026-12-27. Status: accepted. Adds to 0071 (moves and drains) and 0257 (an app that needs more memory moves).

## Question

Who drains a server is read from the newest move off it, and a cancelled move ends the drain it was part of (0071). A
move for memory leaves a server that nobody may be draining. What does it say of a drain?

## Decision

- **It never says who drains the server.** The newest move with another cause does; with none, a person.
- **Cancelled, it stops no drain.** One that began meanwhile goes on, and may book the same app again (`Cancel` in
  `specs/tla/Moves.tla`).
- **The autoscaler begins no drain of a server while an app is leaving it for memory**, until that app runs on its target.
  A server leaves one app at a time, so such a drain would have no move of its own, and would go on as a person's, which
  moves the productions that custom domains pin. Where the move was booked between its look and its drain, it takes the
  drain back. A person may drain the server at any time.
