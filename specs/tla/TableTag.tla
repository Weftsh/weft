------------------------------ MODULE TableTag ------------------------------
(***************************************************************************)
(* Table tag: what the agent's claim loop goes by when it looks whether the*)
(* routing table was read since it went over the apps                      *)
(* (bins/agent/src/table.rs, go_over_what_moved; decision 0043).           *)
(*                                                                         *)
(* A read asks the control plane, writes the table to disk, and notes which*)
(* one that is, its tag. The last two are two steps. The claim loop reads, *)
(* goes over the apps with what is on disk, and notes the tag it did so    *)
(* with. That may take long, and the table is read beside it. So before it *)
(* claims it looks whether the tag is another by now, and if so goes over  *)
(* the apps once more. Its claim carries the tag it went over them with,   *)
(* which the control plane compares.                                       *)
(*                                                                         *)
(* Mode "locked": a read writes and notes under one lock, and the look     *)
(* takes it. "looks": the look does not, as it was. "apart": it does, and a*)
(* read lets go of it between the two.                                     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Changes,    \* how often the control plane's table changes
    Restarts    \* how often the agent stops, at any step, and starts again

None == Changes + 1     \* no tag: this agent has read no table yet
Tables == 0..Changes
Tags == 0..None

VARIABLES
    asked,      \* the control plane's table
    disk,       \* the one on disk
    tag,        \* the one the last read noted
    goneOver,   \* the tag the claim loop last went over the apps with
    runs,       \* the table whose apps run
    reader,     \* who reads, or did last: "claims" (the claim loop) or "beside" (a loop beside it, or a job's thread)
    step,       \* that read: "none" is under way, "asks", "writes" (it was answered) or "notes" (it is on disk)
    got,        \* what it was answered
    loop,       \* the claim loop: "reads", "begins" (a pass over the apps), "passes", "looks", "begins again",
                \* "passes again", "claims" or "held"
    passedBy,   \* a look went on to the claim, with another table on disk than the apps were gone over with
    restarts

vars == <<asked, disk, tag, goneOver, runs, reader, step, got, loop, passedBy, restarts>>

TypeOK ==
    /\ asked \in Tables /\ disk \in Tables /\ runs \in Tables /\ got \in Tables
    /\ tag \in Tags /\ goneOver \in Tags
    /\ reader \in {"claims", "beside"}
    /\ step \in {"none", "asks", "writes", "notes"}
    /\ loop \in {"reads", "begins", "passes", "looks", "begins again", "passes again", "claims", "held"}
    /\ passedBy \in BOOLEAN
    /\ restarts \in 0..Restarts

Init ==
    /\ asked = 0 /\ disk = 0 /\ runs = 0 /\ got = 0
    /\ tag = None /\ goneOver = None
    /\ reader = "claims" /\ step = "none"
    /\ loop = "reads"
    /\ passedBy = FALSE
    /\ restarts = 0

(* A read has written the table and not noted it: it holds the lock. Every other step under it is one step here. *)
Locked == step = "notes" /\ Mode # "apart"

Change ==
    /\ asked < Changes
    /\ asked' = asked + 1
    /\ UNCHANGED <<disk, tag, goneOver, runs, reader, step, got, loop, passedBy, restarts>>

(* One reads at a time (`taking`): the claim loop at the start of a turn, another at any time. The first read is the
   claim loop's. *)
Asks(who) ==
    /\ step = "none"
    /\ IF who = "claims" THEN loop = "reads" ELSE tag # None
    /\ reader' = who
    /\ step' = "asks"
    /\ UNCHANGED <<asked, disk, tag, goneOver, runs, got, loop, passedBy, restarts>>

Answered ==
    /\ step = "asks"
    /\ got' = asked
    /\ step' = "writes"
    /\ UNCHANGED <<asked, disk, tag, goneOver, runs, reader, loop, passedBy, restarts>>

Writes ==
    /\ step = "writes"
    /\ disk' = got
    /\ step' = "notes"
    /\ UNCHANGED <<asked, tag, goneOver, runs, reader, got, loop, passedBy, restarts>>

Notes ==
    /\ step = "notes"
    /\ tag' = got
    /\ step' = "none"
    /\ loop' = IF reader = "claims" THEN "begins" ELSE loop
    /\ UNCHANGED <<asked, disk, goneOver, runs, reader, got, passedBy, restarts>>

(* The claim loop is about to go over the apps (`table_for_a_turn`), for the turn or since the table moved... *)
Begins ==
    /\ loop \in {"begins", "begins again"}
    /\ ~Locked
    /\ goneOver' = tag
    /\ loop' = IF loop = "begins" THEN "passes" ELSE "passes again"
    /\ UNCHANGED <<asked, disk, tag, runs, reader, step, got, passedBy, restarts>>

(* ... and does, with what is on disk by then, for as long as the slowest app takes. *)
Passes ==
    /\ loop \in {"passes", "passes again"}
    /\ runs' = disk
    /\ loop' = IF loop = "passes" THEN "looks" ELSE "claims"
    /\ UNCHANGED <<asked, disk, tag, goneOver, reader, step, got, passedBy, restarts>>

(* Whether the table was read since (`go_over_what_moved`). Once: a table that moves on and on keeps no claim back. *)
Looks ==
    /\ loop = "looks"
    /\ Mode = "looks" \/ ~Locked
    /\ loop' = IF goneOver # tag THEN "begins again" ELSE "claims"
    /\ passedBy' = (passedBy \/ (loop' = "claims" /\ disk # goneOver))
    /\ UNCHANGED <<asked, disk, tag, goneOver, runs, reader, step, got, restarts>>

Claims ==
    /\ loop = "claims"
    /\ loop' = "held"
    /\ UNCHANGED <<asked, disk, tag, goneOver, runs, reader, step, got, passedBy, restarts>>

(* The control plane has another table than the claim carries, and answers. *)
Told ==
    /\ loop = "held" /\ asked # goneOver
    /\ loop' = "reads"
    /\ UNCHANGED <<asked, disk, tag, goneOver, runs, reader, step, got, passedBy, restarts>>

(* The hold runs out, and the claim loop goes over the apps without reading (`sync_as_it_stands`). *)
RanOut ==
    /\ loop = "held" /\ asked = goneOver
    /\ loop' = "begins"
    /\ UNCHANGED <<asked, disk, tag, goneOver, runs, reader, step, got, passedBy, restarts>>

(* The agent stops wherever it is, also between the table and its tag. The next one finds what is on disk. *)
Restart ==
    /\ restarts < Restarts
    /\ restarts' = restarts + 1
    /\ tag' = None /\ goneOver' = None
    /\ step' = "none"
    /\ loop' = "reads"
    /\ UNCHANGED <<asked, disk, runs, reader, got, passedBy>>

Next ==
    \/ Change \/ Answered \/ Writes \/ Notes \/ Begins \/ Passes \/ Looks \/ Claims \/ Told \/ RanOut \/ Restart
    \/ \E who \in {"claims", "beside"} : Asks(who)

(* Fair to the claim loop and to a read under way. Nothing is owed by the read beside, by a hold that runs out or by a
   change. *)
Fairness ==
    /\ SF_vars(Asks("claims")) /\ WF_vars(Answered) /\ WF_vars(Writes) /\ WF_vars(Notes)
    /\ SF_vars(Begins) /\ WF_vars(Passes) /\ SF_vars(Looks) /\ WF_vars(Claims) /\ WF_vars(Told)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------

(* No look goes on to the claim past a table that is on disk and that the apps were not gone over with. *)
NoTablePassedBy == ~passedBy

(* Nor does one have the apps gone over again for nothing. *)
OnlyWhatMoved == [][loop = "looks" /\ loop' = "begins again" => disk # goneOver]_vars

(* What is noted as gone over is what is on disk as the pass begins. *)
NotesWhatIsThere == [][loop' \in {"passes", "passes again"} /\ loop' # loop => goneOver' = disk]_vars

(* A claim says no newer table than the one whose apps run: held with it, nothing would tell the agent of what it left
   out. *)
ClaimsWhatRuns == loop \in {"claims", "held"} => goneOver <= runs

(* What the control plane routes runs in the end. *)
RunsInTheEnd == <>[](runs = asked)
=============================================================================
