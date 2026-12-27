# 1028: A deploy changes a production's memory on every server it is spread over

Date: 2026-12-25. Status: accepted, built with epic #371. It adds to 0257 and 0178, whose words it uses.

## Question

A production may be served from several servers, each with memory of its own set aside for it. What does a deploy that needs
more or less change there, and when?

## Decision

`specs/tla/SpreadMemory.tla` is the rule. The home follows 0257.

1. **More is set aside at the home and on every spread that starts or serves in one step**, or a version goes live where it has
   less than it was given (`must-fail-apart`). A spread whose server has no room for it, or whose older agent holds it to
   less, ends: at once while it starts, by leaving while it serves (`must-fail-stays`). One that has room never
   ends for a deploy (`must-fail-ends`). With no room at the home, nothing changes anywhere.
2. **Less is set aside once the deploy is live** (`must-fail-shrinks`), in one step at the home and on every spread that
   starts or serves with more (`must-fail-leftover`, `must-fail-serves`).
3. **Both steps look at each spread, also when the home's figure stays.** As a deploy is handed out, a spread with less than
   the home gets the home's figure, or ends as in 1.
4. **An older agent's spread keeps 512** while the home has no more than that. Once that agent is updated, step 2 gives the
   spread the live deploy's figure.
5. **A leaving spread keeps what it has**, and one that starts has what its home has then. While a move of the app holds room,
   no spread's figure changes.
6. **A deploy with another figure than the default has the say, also where that is set aside already.** 0257 gave it to none
   then. But a spread that starts later on an older agent has 512, and only a deploy with the say lets step 2 lower it.
7. **A spread that ends for a deploy says so in the team's activity log**, with what it needed and why it could not have it.

## What the model changed

TLC broke three lines of the rule as planned:

- **The store has to know whether the figure of the deploy with the say is its own, or came with a server.** After a failover
  to 512 that deploy is kept with 512 (0257). Step 2 would then take memory from the spreads with no deploy
  (`must-fail-landed`). So a mark is kept with the say. The step that puts the home on another server takes it away, if the
  app has another figure there or an older agent holds it to one. A deploy with the say sets it as it is handed out, but not
  while a move holds room: that one goes on with the figure the app has. Step 2 runs only with the mark. A mark that stays
  when the new server gives less takes memory with no deploy too (`must-fail-keeps`), and one that is not set again leaves
  a spread with more for good (`must-fail-forgets`).
- **A drain's move does what a failover does.** It may give the home another figure too. After either, a spread may have less
  than the home until a deploy sets the mark again.
  2026-12-27: a move for memory does at its switch what a drain's does (`must-fail-returned`).
- **What a server is told does not hang on what the home has** (`must-fail-told`). As planned, a server heard the live
  deploy's figure only while the home had more set aside. Where the home has just that and a spread has more, the new version
  would start there with more, and by 0257's choice 4 might never be lowered. So while the deploy with the say is live and has
  the mark, every server is told its figure, and else what is set aside there. Never more than that: a spread may be leaving
  with less. And never less without the mark: a figure that came with the home's new server is not for a spread
  (`must-fail-hears`).
