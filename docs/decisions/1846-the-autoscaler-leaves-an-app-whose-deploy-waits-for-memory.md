# 1846: The autoscaler leaves an app alone while its deploy waits for memory

Date: 2026-12-28. Status: accepted. Adds to 0257 (choices 3 and 6), 0071, 0093 and 0246.

## Question

A deploy handed out while a move holds room for its app keeps the figure the app has (0257, choice 3). That was written for a
drain, which a person asked for. The autoscaler moves apps too: to even two servers out, off a busy one, and off one it
empties to remove it. An app set to 3000 MB, whose deploy waited since no server had them, was moved to even servers out. The
deploy went live with 512, and nobody was told. May the autoscaler move such an app?

## Decision

**No. While an app's newest deploy waits for more memory than its server has for it, the autoscaler does not move the app.**

- **It evens nothing out with it and takes it off no busy server.** Another app may go instead.
- **It begins no drain of a server that runs such an app.**
- **It says so** where it says why apps stay (0254), and not that the app rests after a move or a cancelled one. With nothing
  else to move, the hold at the limit is written and mailed.
- **Once nothing of the app waits for memory, the next look may move it**: the deploy ended, or its server has the room. An app
  set to more with no deploy waiting moves with what it has, as before. So does one on a server whose agent takes no figures.

**Why**: the person asked for that memory, and the deploy says what it waits for. The autoscaler's reasons can wait or be met by
another app. `specs/tla/AppMemory.tla` has its move apart from a drain (`BookForAutoscaler`), and breaks where it is
booked all the same (`must-fail-evened`).

A person's drain and a failed server still take the app with what it has (0257, choices 3, 7 and 9). So does a drain the
autoscaler had begun, and a move booked just before the deploy came to wait: that deploy is as one made during the move.

What it costs: a server that could have been removed is kept while such a deploy waits. That is only so where a new server
could not hold the app either, or the pool would be short of memory and drain nothing.

The deploys are those in the queue. One whose preview was removed is there until a server of the team next asks for work,
seconds later, and keeps the app until then.

The rule is `wait_for_memory` in `crates/application/src/pool_grown.rs`. Once it is untrue,
`it_stays_and_the_hold_at_the_limit_is_written_and_mailed` fails.

## Not chosen

- **Moving it, and having the deploy wait on the new server**: that one has no room for the figure either, or the app would
  have gone there for memory.
- **Refusing to hand the deploy out during such a move**: the deploy would wait for a move that does nothing for it, and the app
  would still have gone where its figure does not fit.
