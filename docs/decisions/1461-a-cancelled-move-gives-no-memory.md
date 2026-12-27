# 1461: A deploy built for a cancelled move runs with what the app has

Date: 2026-12-27. Status: accepted. Adds to 0257.

## Question

While nothing of an app is routed, as when its first deploy failed, the server it moves to for memory is handed its next
deploy before the switch, with the figure booked there. The move may be cancelled then. The deploy goes live on the server
the app was to leave, built with more than is set aside for it there. Which figure does it run with?

## Decision

**With what is set aside where the app is.** The agent there is told that figure, and once the deploy is live nothing more is
set aside for it. Nobody looked for room for more on that server: it is the one that had none. The next deploy is handed
out as any other, and gets the setting's figure or moves the app again.

`specs/tla/AppMemory.tla` is the rule (`Holds`), checked from a failed first deploy by `AppMemoryFailedMC`. Setting the
booked figure aside there breaks `RoomKept` (`must-fail-unbooked`), and telling the agent it breaks `ToldWithin`
(`must-fail-told`).

## Not chosen

- **Failing the deploy**: it was built, and serves with less memory. The app has nothing else that does.
- **Looking for room again once it is live**: a version that serves would move, or wait, for a setting that the next deploy
  takes up anyway.
