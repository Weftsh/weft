# 0246: Apps move to even servers out

Date: 2026-12-23. Status: accepted. It changes 0024, 0025 and 0071, and adds to 0093.

## Question

A team at its account's limit can have one server full and another almost empty: the next deploy waits while memory the team
pays for goes unused. When may Weft move an app only because of memory, and what keeps such moves from going on for ever?

## Decision

- **Fullness** is the share of an active server's memory that is set aside, booked moves counted with it.
- **When** the fullest server is at least 30 percentage points fuller than the emptiest, one app moves from the first to the
  second, as any move goes (0071): only to a server that takes its kind (0024) and has room. If none can, the next two
  servers that far apart are tried.
- **Never too far.** No app moves if its new server would then be fuller than the one it leaves.
- **Rest.** An app that moved in the last 24 hours, for any reason, or whose move was cancelled in them, is passed over, and
  the next one is taken.
- **One at a time**, and none while another move of the team is under way.
- **An app from a folder stays** (2026-12-23), if any deployment routed as it has no commit: only the bucket may have its
  build (0096), and no look knows that it does. A drain moves it.
- **No hold at the limit is told** (2026-12-23) while an app is left to move, or while a move the autoscaler booked is under
  way, which may make room. A move that ends after a hold repeats none.
- **A server is still added first** when memory is short below the limit (0025, 0093). Weft evens out where it would
  otherwise hold.
- **The warm spare stays** (0093): evening out never takes away the last room for one more production app.
- **Asked again as it is booked**, all but the choice of the app, under the pool's lock. `MoveStore::book` does not ask today
  about room, how full both servers are, rest, or the team's moves between other servers. For these moves it must.
  `MoveStore::book_even` does (2026-12-23): it books only while every active server holds, has and takes what it did when the
  move was decided, so the rule still allows it. The next look decides again what that refuses.

## Why these numbers

- **30 points.** A move costs visitors a cold start, and a team without a bucket a second build. A production (512 MB) is 50
  points of a 1 GB server and 12.5 of a 4 GB one: small servers even out by one app, large ones are left alone at two apps
  apart. It says how even is even enough. "Never too far" is what ends the moves.
- **24 hours.** An app's visitors meet at most one such cold start a day, this rule and the one for busy servers do not send an
  app to and fro, and the others get their turn when a move is cancelled. A cancelled move takes 45 minutes at most, and the
  cooldown 5: a day has room for 28. Only with more apps than that, each running into the deadline, could the first
  come round again before the last had its turn.

## Why it ends

Add up, over the servers, the square of what is set aside divided by the memory. An app of size `a` that goes from a server of
memory `S` with `u` set aside to one of `T` with `v` lowers the sum by `a * ((u - a)/S - (v + a)/T + u/S - v/T)`. The first
difference is not negative, as the target is not the fuller one after; so the second is above zero. The sum falls with
each move, for any sizes and labels, so no arrangement comes back, and there are only so many.

An app whose move is always cancelled is tried once a day while the servers stay apart. It never changes server.

## The model

`Autoscaler.tla` has this beside the other decisions; `specs/README.md` has the claims and the broken versions. Its apps are all
of one size, so it cannot show the warm spare being lost. In the code it can be, since previews set aside half of what a
production does: a test of the rule must hold that.

`Placement.tla` is not changed: no agent moves an app. An agent still places only apps that are placed nowhere.
