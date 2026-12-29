# 1011: A run of main that no Mac took asks for the next, six in a row

Date: 2026-12-26. Status: accepted. Adds to 0215 and 0267. Changed by 2199: which commit a run checks, and which
other run stops it from asking.

## Question

`mac.yml` checks `main` on a Mac after a merge. On 24 December GitHub had none for 70 of 146 runs, and ended their job after
about a quarter of an hour. Then nobody checked that merge, and nobody heard of it. Who asks again, how often, and what if
others push meanwhile?

## Decision

The run does it itself, in its last job, `mac-again` (`tools/lib/mac-again.sh`). When GitHub says that no runner took the job
`mac`, it starts a new run of `mac.yml` on `main` with a count one higher. It starts none when another run is not over, which
will check `main` as it is then, or while an open issue has `stop-all`. The order is that of `specs/tla/MacRuns.tla`: the look for
another run is the last thing before the request.

**Six in a row.** With about every second run left without a Mac, one more try still leaves one merge in four unchecked. Six
leave one or two in a hundred, if each run is as likely as the last to get none. GitHub takes at least fifteen minutes
to give up, so six are spread over an hour and a half with no pause of ours. Then a person hears of it: the sixth opens "No Mac
came for main" with `needs-lundin`, or adds to the open one. It is no fault in the code, and the issue says so. The next run
that a Mac took closes it, green or red: a red one has an issue of its own.

**A new run, not the old one again.** A new run carries the count as an input. GitHub's "run again" keeps the count the run had,
and without a count that grows they would never end (`MacRunsMC.must-fail-forgets.cfg`). Nor may what is asked for be held to
the commit of the run that asks: it would take the place of a newer push's run, which waits (`MacRunsMC.must-fail-old.cfg`).

**A push at the same moment.** One run goes and one waits, and one that comes takes the place of the one that waits. A push
between the look and the request has its run replaced by the one asked for, which checks that push's commit, or a newer one. It
has as few as one try left then, and the issue still comes if that one gets no Mac.

**What counts as no Mac.** GitHub calls the job `cancelled`, with no steps, also when somebody stopped it before a Mac came.
Only the annotation on its check run tells the two apart, so the script reads that. Should GitHub change those words, nothing is
asked for, and the summary says that the run did not end for want of a Mac. The words are held to four recorded runs
(`tools/lib/mac-again-answers/`).

## What it costs

- No merge, deploy or `gates` waits for it. On `main` each run has one more short job on Linux. On a pull request it is skipped.
- `mac-again` may write `actions` and `issues`. It runs on `main` alone, and one script of `main`. The job that compiles and
  runs the code has neither permission.
- While pushes never stop and no Mac ever comes, each run may find another that waits, and nobody is told
  (`specs/tla/MacRuns.md`).

## Not chosen

- **A workflow of its own that waits**, as `main-again.yml` does: it has a deploy to see through. Here the next run carries all
  there is to know.
- **A pause between two tries**: GitHub's own quarter of an hour is one.
- **Asking again on a pull request**: a merge does not wait for a Mac, and `main` is checked after it.
