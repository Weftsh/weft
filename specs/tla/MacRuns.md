# `MacRuns.tla`

## What it models

The runs of `.github/workflows/mac.yml` on `main`, as #1009, #1011 and #2199 build them: pushes at any moment, for ever or
until they stop, whose runs come late and in any order; GitHub's queue, where one run goes, one waits, and one that comes takes
the place of the one that waits; each run checking `main` as it is when it starts, and ending green, red or with no Mac; and a
run that no Mac took, which looks for another that is not over and then, in a step of its own, starts one with a count one
higher, up to six

## What was checked

**Yes**, every CI run that touches a spec: every state of `MacRunsMC` (5,616 of them: any number of pushes, up to three
whose runs have not come yet, six runs in a row), with liveness. Four broken versions must break: a run that checks the commit
of its own push, one that asks for its own old commit again, one that forgets the count, and a run that comes and ends the one
that is going. `MacRunsBlindMC` (5,602) asks without a look, and holds too

## What `MacRuns` claims

- `NewestIsAnswered`: once the pushes stop, a Mac checked the newest one's code, or an issue says that no Mac came, in whichever
  order the runs came.
- `StartedRunEnds` and `RunsEnd`: no run that comes ends the one that is going, so runs end also while pushes never stop.
- `NeverOlder`: no run, of a push or asked for, checks older code than the one whose place it takes would have.
- `CountHolds` and `ToldOnlyThen`: no count goes over six, and the issue is written only after six runs in a row that no
  Mac took.
- `RedIsTold`: every run that a Mac took and that failed is told.

`MacRunsMC.must-fail-own.cfg` is the workflow as it was before #2199: an older push's run comes last, takes the newest one's
place and checks its own commit, and nobody checks the newest. `MacRunsMC.must-fail-old.cfg` asks for its own commit again, and
takes the place of a push that came after the look. `MacRunsMC.must-fail-forgets.cfg` starts each run at 1: no Mac ever comes, and nobody hears of it. In
`MacRunsMC.must-fail-cancels.cfg` runs come faster than one ends, and each ends the one before it.

`MacRunsBlindMC` asks without looking for another run, and every claim holds: a push just after the look brings the same. The
look saves no Mac either, since one run waits with or without it. It is there for the push that came while the run was going:
that keeps its own six tries, and no issue says that no Mac came while its run waits. A push just after the look may have
as few as one try left.

Not promised: while pushes never stop and no Mac ever comes, each run may find another that waits, and then nobody is told.

Taken as given, and not tried at GitHub: every push's run comes in the end, `main` as a run reads it is no older than any push
whose run has come, and a run that is asked for is there at once. Its own commit does not matter: it checks `main` when it
starts. Also taken as given: every run ends, GitHub answers its last job, and nothing is held back by `stop-all`. The model
reads `main` at the start of a run. The workflow does it a little later, when a Mac has come, and a push in between is checked
one run sooner. Not modelled, as rare: a person who stops a run, or starts one by hand, which counts as 1.
