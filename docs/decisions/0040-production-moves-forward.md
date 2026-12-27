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
  production stand as it left them and its team's webhooks are told (`JobQueue::told`, `jobs.untold_since`; decision
  0236). While it is held, a repeated report finishes what the first left, and it is handed out again a minute later to
  whichever control plane looks. Once it is told, a repeated report changes nothing (but for a build the release before
  this ended without marking it, its deployment still building: that one is ended), so an answer lost on its way never
  takes production back from where a person has put it since. One build that cannot be ended holds up no other, and no
  server's claim.
- **Nobody need report twice** (Changed 22 December 2026). The queue handed out the builds that failed alone, and counted
  on the server of one that succeeded to report it again. The agent never did, and a server may be gone by then, so a
  production build kept ready as its control plane stopped went live only once somebody deployed or promoted. Now:
  - The agent keeps a report that got no answer (the control plane out of reach, or failing) and sends it again with
    every turn, before it claims anything more, for as long as it takes; the rest of its work goes on meanwhile, and what
    follows a report is done once it is taken. An answer that refuses the report ends it. An agent that stops lets go of
    it: nothing is kept for the next one, since the queue does not wait for a server that may be gone.
  - The queue hands out a build that succeeded as it does one that failed. Where its deployment is ready, production moves
    as its report would have moved it, under the same rules, and its team is told.
  - Where its deployment is not, the queue knows that the build succeeded and nothing more. Its warnings, its commit's
    words, what it runs (the Node release, the processes), and even whether it was built or skipped by the project's rules
    were in the report alone. So it is never called ready: **it is built again**, as one whose server went quiet is, and
    once it has had its tries it fails, and says to deploy it again. The other way, ready with what is known, would send
    visitors to a deploy that was skipped and has no build, or that nobody can say how to run.
- **A person who promotes an older deployment passes over the newer ones that stand ready** (Changed 22 December 2026).
  A promotion made a minute late, or by a report sent again an hour later, would otherwise take production from the
  deployment they had just chosen, since a build is newer than it. The alias keeps which builds were passed over
  (`aliases.passed_over`, the newest 50): none of them goes live by itself, and a person may promote any. A build that
  finishes afterwards goes live as before. (Changed 27 December 2026: once 50 are kept, a build older than all of them
  waits for a person too, as it may have been passed over and forgotten. The API's `going_live` goes by the same rule.)
- **A person's promote and rollback are unchanged**: any ready deployment, older or newer, without rebuilding. (Changed
  23 December 2026: any of production's own. A preview is built again as production's first, decision 0248.)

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
2026), and `must-fail-again` promotes on every repeated report, over a person's own promotion. With its server gone too,
`must-fail-reports` waits for a report nobody sends (the code before 22 December 2026), `must-fail-guess` calls a build
ready that the queue alone knows of, and `must-fail-gives-way` lets a late promotion pass a person's own.
