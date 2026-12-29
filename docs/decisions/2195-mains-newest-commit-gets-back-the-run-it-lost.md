# 2195: main's newest commit gets back the run that an older one took

Date: 2026-12-29. Status: accepted. Adds to 0264 and 0267.

## Question

On `main` one CI run goes and one waits, and one deploy goes and one waits (0264). The run that comes takes the place of the
one that waits. That was right as long as the run which comes last is of the newest commit, and GitHub does not promise it: on
#2153 the runs of two events came the other way round. An older push's CI run can end the newest one's before it began. An older
commit whose CI ends last does the same to the newest one's deploy. How does the newest commit always get its CI run and its
deploy?

## Decision

**The queues stay, and `main-again.yml` asks again for what the newest commit lost.** It was woken by a red CI run. Now a CI run
or a deploy of `main` that was cancelled wakes it too.

**It goes by `main` as it is, not by the run that woke it.** Jobs of `main-again.yml` stand in a queue as well, where one can
take another's place. A job that looks at `main` answers for each one it replaced. `tools/factory/main_again.py` asks:

1. Which is the newest commit of `main`'s history that has a CI run? It follows the first parents from `main`'s head, never
   the runs' ids. A push of documents that starts no CI is passed over.
2. Was each CI run of it cancelled before a job began? Then that run starts again. Did it fail at its first attempt? Then its
   failed jobs run again, once, as 0267 has it.
3. Was each deploy of the newest commit CI passed on cancelled before it began? Then it starts one.

**It stays until the deploy it asked for began**, not only until it waits. GitHub may tell no workflow of the end of a run that
a workflow asked for, so if that one lost its place, nobody would come.

It asks for nothing while an open issue has `stop-all`, and never for a run that a person stopped after it began. One that a
person cancels while it waits looks like one that lost its place, and starts again: stop it once it goes, or set `stop-all`.

`specs/tla/MainDeploys.tla` starts the CI runs of the pushes in any order. It breaks with the job as it was, with one that goes by
the run that came last, and with one that does not look after the deploys. What 0264 could not promise when a person runs an
older commit's CI again holds now too.

## What it costs

- A job of seconds whenever a CI run on `main` is cancelled, which in a burst of pushes is about one in four. No run waits for it.
- When the newest commit did lose its run, it waits for the run that is going, as it would have, and the older one's is
  cancelled in its turn. A lost deploy starts again after a minute and a half.
- No new permission: the job could start and stop workflows already.

## Not chosen

- **A group for each commit on `main`**, as pull requests have (2184): every push's CI beside the others, which 0264 refused.
- **An older push's run that ends itself**: by then it has taken the place.
- **A deploy that takes the newest commit CI passed on, whichever run started it**: a Deploy run is named after its commit as it
  is made, and `live.yml` looks at that one.
