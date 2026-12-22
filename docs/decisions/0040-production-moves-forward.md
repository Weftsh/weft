# 0040: Production moves forward on its own, and a rollback holds

Date: 2026-12-02. Status: accepted.

## Question

The PRD says "merge to main → new immutable revision → alias moves atomically" and "rollback = move the alias
back". It does not say what happens when builds finish out of order, or when a build finishes after a
rollback. Until now every ready build of the production branch was promoted as it finished.
`specs/tla/Deploys.tla` shows two ways that goes wrong:

- Two pushes a minute apart, the first build slower: production ends on the older commit.
- Someone rolls back a bad deploy while a build of the same bad code is still running: the build finishes and
  puts it back.

## Decision

- **A finished build goes live on its own only if it is newer** than the deployment production serves, in the
  order the store keeps deploys (Postgres's sequence, not anyone's clock). An older one stays a ready
  deployment, which anyone may promote.
- **A rollback holds.** After `weft rollback`, builds of the production branch that finish do not go live
  until a person promotes a deployment, any one, which turns automatic promotion back on. This is what
  Vercel's Instant Rollback does. `weft deployments list` says so under production, and `rolled_back` is on
  production's deployment on the wire.
- **"Newer" is judged inside the compare-and-set**, against the alias the write is conditioned on, and the
  check runs again on a conflict. Judging it against an earlier read (the model's `must-fail-stale`) lets an
  older build replace a newer one that went live in between.
- **A build's end is finished whatever stops half way** (Changed 21 December 2026). A build ends in the job queue, then
  in its deployment, then in production's alias, and until now a control plane that stopped, or a store that failed,
  between two of them left the rest undone for good: a build that ran out of tries read "Building" for ever, with every
  other that ran out in the same look, and a production build kept ready never went live, its server's repeated report
  taken as done. The queue now holds a deploy's build as untold from the write that ends it until its deployment and
  production stand as it left them (`JobQueue::told`, `jobs.untold_since`). While it is held, a repeated report finishes
  what the first left, and one that failed is handed out again a minute later to whichever control plane looks. Once it
  is told, a repeated report changes nothing (but for a build the release before this ended without marking it, its
  deployment still building: that one is ended), so an answer lost on its way never takes production back from where a
  person has put it since; a promote made while a build is still untold, the store failing between, gives way to that
  build as it would have had the store not failed. One build that cannot be ended holds up no other, and no server's claim.
- **A person's promote and rollback are unchanged**: any ready deployment, older or newer, without rebuilding.

## Why

- Production should never go backwards because one build was slower than another. Pushes that land close
  together are common, and so are build times that vary.
- A rollback is a person saying "not that code". A build that was already running when they said it is
  usually that code, so it must not undo their decision unasked.
- The store's order is the order the deploys were made. Clocks on two control planes can disagree.

## What the model claims

`specs/tla/Deploys.tla` (`specs/README.md`): production always serves a ready revision; an automatic promotion
never moves it to an older one; after a rollback only a person moves it; and left alone, it ends on the newest
deploy that built. `must-fail-naive` is the code before this decision, `must-fail-nopin` checks "newer" but
lets builds override a rollback, and `must-fail-stale` judges "newer" against an earlier read.
`DeploysReportsMC`'s `must-fail-once` takes a repeated report as done though production never moved (the code before 21 December
2026), and `must-fail-again` promotes on every repeated report, over a person's own promotion.
