# `MacRuns.tla`

## What it models

The runs of `.github/workflows/mac.yml` on `main`, as #1009 and #1011 build them: pushes at any moment, for ever or
until they stop; GitHub's queue, where one run goes, one waits, and a newer one takes the place of the one that waits;
each run ending green, red or with no Mac; and a run that no Mac took, which looks for a newer run and then, in a step
of its own, starts one of `main`'s newest commit with a count one higher, up to six

## What was checked

**Yes**, every CI run that touches a spec: every state of `MacRunsMC` (358 of them: any number of pushes, six runs in a
row), with liveness. Three broken versions must break: a run that asks for its own old commit again, one that forgets
the count, and a push that ends the run that is going. `MacRunsBlindMC` (358) asks without a look, and holds too

## What `MacRuns` claims

- `NewestIsAnswered`: once the pushes stop, a Mac ended a run of the newest one, or an issue says that no Mac came.
- `StartedRunEnds` and `RunsEnd`: no push ends a run that is going, so runs end also while pushes never stop.
- `NeverOlder`: what is asked for never checks older code than the run whose place it takes.
- `CountHolds` and `ToldOnlyThen`: no count goes over six, and the issue is written only after six runs in a row that no
  Mac took.
- `RedIsTold`: every run that a Mac took and that failed is told.

`MacRunsMC.must-fail-old.cfg` asks for its own commit again, as GitHub's "run again" does, and takes the place of a push that
came after the look. `MacRunsMC.must-fail-forgets.cfg` starts each run at 1: no Mac ever comes, and nobody hears of it. In
`MacRunsMC.must-fail-cancels.cfg` pushes come faster than a run ends, and each ends the one before it.

`MacRunsBlindMC` asks without looking for a newer run, and every claim holds: a push just after the look brings the same. The
look saves no Mac either, since one run waits with or without it. It is there for the push that came while the run was going:
that keeps its own six tries, and no issue says that no Mac came while its run waits. A push just after the look may have
as few as one try left.

Not promised: while pushes never stop and no Mac ever comes, each run may find a newer one, and then nobody is told.

Taken as given, and not tried at GitHub: a push has its run at once, and a run that is asked for is there at once, with the
commit `main` has then. Were it made later of the commit from before, it could take the place of a newer push. Also taken as
given: every run ends, GitHub answers its last job, and nothing is held back by `stop-all`. Not modelled, as rare: a person
who stops a run, or starts one by hand, which counts as 1.
