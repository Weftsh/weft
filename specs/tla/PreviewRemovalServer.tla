------------------------ MODULE PreviewRemovalServer ------------------------
(***************************************************************************)
(* How a server deletes the builds that are gone (decision 1000;          *)
(* bins/agent/src/gone_builds.rs). `PreviewRemoval` says when one is gone, *)
(* and that it is so for good.                                             *)
(*                                                                         *)
(* One address, the deployments it had, and one server. The control plane  *)
(* routes the address to one that is not gone. The server fetches that     *)
(* table, and then writes down what it serves: while it has no build of    *)
(* what is routed, the one it served before stands in for it. A job makes  *)
(* a build, handed over before the server knows of it. Beside all that the *)
(* server asks which builds it holds are gone, of those it does not use,   *)
(* looks again as it begins to delete one, and deletes its files one after *)
(* another. A command, a person's or a cron's, runs in a copy of a build:  *)
(* it begins in a turn no build is deleted in, and only on one that is     *)
(* whole. The agent may stop between any two steps, and the next one       *)
(* knows only what is on the disk and what runs.                           *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "as-routed": a build counts as used when the control plane routes to    *)
(*   it, not when this server serves it.                                   *)
(* "trusting": it does not look again once it was told.                    *)
(* "beside-a-table": it begins while a table that was fetched is not       *)
(*   written down yet.                                                     *)
(* "beside-a-job": a job begins to make a build that is being deleted.     *)
(* "beside-a-command": a command begins while its build is being deleted,  *)
(*   having found it whole a moment before.                                *)
(* "half": a command begins on whatever folder of a build there is.        *)
(* "whole-only": it asks only about builds that are whole.                 *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS Most, Flaw

VARIABLES
    gone,       \* the deployments that are gone
    routed,     \* the one the control plane routes the address to, or None
    table,      \* the one the table names that was fetched and is not written down yet, or Nothing
    served,     \* the one this server serves (`routes.json`), or None
    disk,       \* disk[r]: its build here is "none", "part" (being made, or some of it deleted) or "whole"
    runs,       \* those a process runs from
    job,        \* what a job does here: "none", "handed" (the server has not begun it) or "builds", and of which
    copies,     \* the build a command copies and runs in the copy of, or None
    told,       \* those the server was told are gone, and has not deleted yet
    deleting,   \* the one it deletes, or None
    taken,      \* those it deleted something of, and no job began to make since
    stopped     \* the agent has stopped, which it does once

vars == <<gone, routed, table, served, disk, runs, job, copies, told, deleting, taken, stopped>>

Builds == 1..Most
None == 0
Nothing == -1
NoJob == [does |-> "none", of |-> None]

Init ==
    /\ gone = {} /\ routed = None /\ table = Nothing /\ served = None
    /\ disk = [r \in Builds |-> "none"]
    /\ runs = {} /\ job = NoJob /\ copies = None /\ told = {} /\ deleting = None /\ taken = {} /\ stopped = FALSE

Makes(r) == job = [does |-> "builds", of |-> r]
\* What it neither asks about nor deletes.
Used(r) == r = (IF Flaw = "as-routed" THEN routed ELSE served) \/ r \in runs \/ Makes(r)
Held == {r \in Builds : disk[r] = "whole" \/ (disk[r] = "part" /\ Flaw # "whole-only")}

-----------------------------------------------------------------------------
\* The control plane.

Routes(r) ==
    /\ r \notin gone
    /\ routed' = r
    /\ UNCHANGED <<gone, table, served, disk, runs, job, told, deleting, taken, stopped, copies>>

\* A removal takes the address from the one that is gone in the same step.
Goes(r) ==
    /\ r \notin gone
    /\ gone' = gone \cup {r}
    /\ routed' = IF routed = r THEN None ELSE routed
    /\ UNCHANGED <<table, served, disk, runs, job, told, deleting, taken, stopped, copies>>

\* It hands out the build of one the server lacks and that is not gone. The word is on its way.
Hands(r) ==
    /\ job = NoJob
    /\ r \notin gone /\ disk[r] # "whole"
    /\ job' = [does |-> "handed", of |-> r]
    /\ UNCHANGED <<gone, routed, table, served, disk, runs, told, deleting, taken, stopped, copies>>

-----------------------------------------------------------------------------
\* The server's routes, jobs and processes.

Fetches ==
    /\ table = Nothing
    /\ table' = routed
    /\ UNCHANGED <<gone, routed, served, disk, runs, job, told, deleting, taken, stopped, copies>>

Has(r) == r \in Builds /\ disk[r] = "whole" /\ ~Makes(r)

WritesDown ==
    /\ table # Nothing
    /\ served' = IF table # None /\ ~Has(table) /\ Has(served) THEN served ELSE table
    /\ table' = Nothing
    /\ UNCHANGED <<gone, routed, disk, runs, job, told, deleting, taken, stopped, copies>>

JobBegins ==
    /\ job.does = "handed"
    /\ deleting = None \/ Flaw = "beside-a-job"
    /\ job' = [job EXCEPT !.does = "builds"]
    /\ disk' = [disk EXCEPT ![job.of] = "part"]
    /\ taken' = taken \ {job.of}
    /\ UNCHANGED <<gone, routed, table, served, runs, told, deleting, stopped, copies>>

\* Its processes run before any table names it.
JobEnds ==
    /\ job.does = "builds"
    /\ \/ disk' = [disk EXCEPT ![job.of] = "whole"] /\ runs' = runs \cup {job.of}
       \/ disk' = [disk EXCEPT ![job.of] = "none"] /\ UNCHANGED runs
    /\ job' = NoJob
    /\ UNCHANGED <<gone, routed, table, served, told, deleting, taken, stopped, copies>>

\* It runs what it serves and nothing else, beside what a job makes.
KeepsRouted ==
    /\ runs' = {r \in Builds : (r = served /\ Has(r)) \/ (r \in runs /\ Makes(r))}
    /\ UNCHANGED <<gone, routed, table, served, disk, job, told, deleting, taken, stopped, copies>>

-----------------------------------------------------------------------------
\* A command on the server: a cron's runs beside a job. Any build may be named, one that is gone too; one that is not
\* whole is refused, which changes nothing.

CommandBegins(r) ==
    /\ copies = None
    /\ \/ disk[r] = "whole" /\ deleting = None
       \/ Flaw = "beside-a-command" /\ deleting = r
       \/ Flaw = "half" /\ disk[r] = "part" /\ deleting = None
    /\ copies' = r
    /\ UNCHANGED <<gone, routed, table, served, disk, runs, job, told, deleting, taken, stopped>>

CommandEnds ==
    /\ copies # None
    /\ copies' = None
    /\ UNCHANGED <<gone, routed, table, served, disk, runs, job, told, deleting, taken, stopped>>

-----------------------------------------------------------------------------
\* The server's deletion.

\* What it is told holds for good, so the question and its answer are one step here.
Asks ==
    /\ told = {} /\ deleting = None
    /\ told' = {r \in Held : ~Used(r)} \cap gone
    /\ told' # {}
    /\ UNCHANGED <<gone, routed, table, served, disk, runs, job, deleting, taken, stopped, copies>>

Begins(r) ==
    /\ r \in told /\ deleting = None
    /\ table = Nothing \/ Flaw = "beside-a-table"
    /\ ~Used(r) \/ Flaw = "trusting"
    /\ r # copies
    /\ deleting' = r
    /\ disk' = [disk EXCEPT ![r] = "part"]
    /\ taken' = taken \cup {r}
    /\ told' = told \ {r}
    /\ UNCHANGED <<gone, routed, table, served, runs, job, stopped, copies>>

\* One in use by now is left alone, and asked about again.
LeavesIt(r) ==
    /\ r \in told /\ deleting = None
    /\ Used(r) /\ Flaw # "trusting"
    /\ told' = told \ {r}
    /\ UNCHANGED <<gone, routed, table, served, disk, runs, job, deleting, taken, stopped, copies>>

Ends ==
    /\ deleting # None
    /\ disk' = [disk EXCEPT ![deleting] = "none"]
    /\ taken' = taken \cup {deleting}
    /\ deleting' = None
    /\ UNCHANGED <<gone, routed, table, served, runs, job, told, stopped, copies>>

\* The apps run on, and what was half made or half deleted stays as it is.
Stops ==
    /\ ~stopped /\ stopped' = TRUE
    /\ table' = Nothing /\ job' = NoJob /\ told' = {} /\ deleting' = None /\ copies' = None
    /\ UNCHANGED <<gone, routed, served, disk, runs, taken>>

-----------------------------------------------------------------------------
Next ==
    \/ \E r \in Builds : Routes(r) \/ Goes(r) \/ Hands(r) \/ Begins(r) \/ LeavesIt(r) \/ CommandBegins(r)
    \/ CommandEnds \/ Fetches \/ WritesDown \/ JobBegins \/ JobEnds \/ KeepsRouted \/ Asks \/ Ends \/ Stops

\* Tables come and go all the while, and commands may: it tries again until it finds a moment between two of either.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Fetches) /\ WF_vars(WritesDown) /\ WF_vars(JobEnds) /\ WF_vars(KeepsRouted) /\ WF_vars(Ends)
    /\ WF_vars(CommandEnds) /\ SF_vars(CommandEnds /\ table = Nothing)
    /\ SF_vars(JobBegins) /\ SF_vars(Asks)
    /\ \A r \in Builds : SF_vars(Begins(r)) /\ SF_vars(LeavesIt(r))

-----------------------------------------------------------------------------
TypeOK ==
    /\ gone \subseteq Builds /\ runs \subseteq Builds /\ told \subseteq Builds /\ taken \subseteq Builds
    /\ routed \in {None} \cup Builds /\ served \in {None} \cup Builds /\ deleting \in {None} \cup Builds
    /\ copies \in {None} \cup Builds
    /\ table \in {Nothing, None} \cup Builds
    /\ disk \in [Builds -> {"none", "part", "whole"}]
    /\ job.does \in {"none", "handed", "builds"} /\ job.of \in {None} \cup Builds
    /\ stopped \in BOOLEAN

\* Nothing is taken of what the server serves (in place of another too), of what runs, nor of what a job makes.
TakesNothingInUse == \A r \in taken : r # served /\ r \notin runs /\ ~Makes(r)

\* A command runs in a copy of a whole build, or not at all.
CopiesOnlyWhole == copies # None => disk[copies] = "whole"

\* Nor of what the control plane did not say is gone.
TakesOnlyWhatIsGone == taken \subseteq gone

\* What is gone leaves the server whole, once the server does not serve it in place of another any more: also when the
\* agent stopped half way.
GoneIsDeleted ==
    \A r \in Builds : (r \in gone /\ served # r) ~> (disk[r] = "none" \/ served = r)
=============================================================================
