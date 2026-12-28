------------------------------ MODULE StepTold ------------------------------
(***************************************************************************)
(* A step of something a store keeps, saved with the entry that tells its  *)
(* team of it (TellsOfMoves in crates/ports/src/tells_of_moves.rs, both    *)
(* stores).                                                                *)
(*                                                                         *)
(* One thing, a move say, stands at a place and goes from there by a step  *)
(* of its table, which may have more than one way on (a move is switched,  *)
(* or called off). A step comes due when something outside says so. Each    *)
(* control plane reads where the thing stands, picks a step that is due    *)
(* there and takes it, by a compare-and-set on that place. A step brings   *)
(* no entry, one or two: a failover that also ends a move brings two.      *)
(* Meanwhile a write fails, or a control plane stops. A step that took and *)
(* whose answer was lost is a step here, and the read that comes after it. *)
(*                                                                         *)
(* A table never leads back to a place it left, as a move's does not. Some *)
(* things told this way do come back, a custom domain or a server that     *)
(* drains: each time is a step of its own there (StepTold.md). A server    *)
(* that is offline again is ServerOffline's.                               *)
(*                                                                         *)
(* Mode "correct": the entries are written in the step, all or none.       *)
(* "split": the step first, each entry in an action after it. "blind": the *)
(* entries are written whether or not the step took.                       *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,
    Steps,      \* the table: each step's place it goes from, place it leads to, and how many entries it brings
    Start,      \* the place the thing begins at
    Faults,     \* how many writes fail, or control planes stop: keeps the model finite
    Mode

VARIABLES
    place,      \* where the thing stands
    due,        \* the steps something outside asked for
    taken,      \* the steps that were taken
    log,        \* log[s]: how many entries there are of step s
    mind,       \* mind[p]: the step plane p read as due and is to take
    left,       \* left[p]: how many entries of it plane p has yet to write ("split" alone)
    pc,         \* pc[p]: "idle", "read" once it has read, "owes" once it took a step and has yet to write of it
    faults

vars == <<place, due, taken, log, mind, left, pc, faults>>

Init ==
    /\ place = Start
    /\ due = {}
    /\ taken = {}
    /\ log = [s \in Steps |-> 0]
    /\ mind \in [Planes -> {CHOOSE s \in Steps : TRUE}]
    /\ left = [p \in Planes |-> 0]
    /\ pc = [p \in Planes |-> "idle"]
    /\ faults = 0

\* Something outside asks for step s: a build is there, a server failed, an agent gave up.
Asked(s) ==
    /\ s \notin due
    /\ due' = due \cup {s}
    /\ UNCHANGED <<place, taken, log, mind, left, pc, faults>>

\* Plane p reads where the thing stands, and finds step s due there.
Read(p, s) ==
    /\ pc[p] = "idle"
    /\ s \in due
    /\ s.from = place
    /\ mind' = [mind EXCEPT ![p] = s]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<place, due, taken, log, left, faults>>

\* Plane p takes the step it read as due, if the thing still stands where the step goes from.
Take(p) ==
    LET s == mind[p]
        took == place = s.from
        says == IF Mode = "blind" THEN TRUE ELSE took /\ Mode /= "split"
        owes == took /\ Mode = "split" /\ s.says > 0
    IN
    /\ pc[p] = "read"
    /\ IF took
          THEN place' = s.to /\ taken' = taken \cup {s}
          ELSE UNCHANGED <<place, taken>>
    /\ log' = IF says THEN [log EXCEPT ![s] = @ + s.says] ELSE log
    /\ left' = [left EXCEPT ![p] = IF owes THEN s.says ELSE 0]
    /\ pc' = [pc EXCEPT ![p] = IF owes THEN "owes" ELSE "idle"]
    /\ UNCHANGED <<due, mind, faults>>

\* "split": one entry of a step that took.
Write(p) ==
    /\ pc[p] = "owes"
    /\ log' = [log EXCEPT ![mind[p]] = @ + 1]
    /\ left' = [left EXCEPT ![p] = @ - 1]
    /\ pc' = [pc EXCEPT ![p] = IF left[p] = 1 THEN "idle" ELSE "owes"]
    /\ UNCHANGED <<place, due, taken, mind, faults>>

\* A write of plane p's fails, or it stops: nothing of the action it was at is made, and nothing remembers what it owed.
Fails(p) ==
    /\ pc[p] /= "idle"
    /\ faults < Faults
    /\ faults' = faults + 1
    /\ left' = [left EXCEPT ![p] = 0]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<place, due, taken, log, mind>>

\* The thing stands where no step goes from, and nobody is at anything: a place to rest.
Rests ==
    /\ \A s \in Steps : s.from /= place
    /\ \A p \in Planes : pc[p] = "idle"
    /\ UNCHANGED vars

Next ==
    \/ \E s \in Steps : Asked(s)
    \/ \E p \in Planes : (\E s \in Steps : Read(p, s)) \/ Take(p) \/ Write(p) \/ Fails(p)
    \/ Rests

\* Control planes keep looking, and one does what it began. Nothing has to be asked for, and nothing has to fail.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes : WF_vars(\E s \in Steps : Read(p, s)) /\ WF_vars(Take(p)) /\ WF_vars(Write(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ place \in {Start} \cup {s.to : s \in Steps}
    /\ due \subseteq Steps
    /\ taken \subseteq due
    /\ log \in [Steps -> Nat]
    /\ mind \in [Planes -> Steps]
    /\ left \in [Planes -> 0..2]
    /\ pc \in [Planes -> {"idle", "read", "owes"}]
    /\ faults \in 0..Faults

\* No step is taken without all of its entries: whoever looks right after it finds them.
NeverUntold == \A s \in taken : log[s] >= s.says

\* No entry tells of a step that was not taken.
NeverUntrue == \A s \in Steps : log[s] > 0 => s \in taken

\* No step is told twice.
NeverTwice == \A s \in Steps : log[s] <= s.says

\* Where a step is due, the thing goes on from there in the end, by that step or by another, and that one is told whole.
DueIsTold ==
    \A s \in Steps :
        (s \in due /\ place = s.from) ~> (\E t \in taken : t.from = s.from /\ log[t] = t.says)
=============================================================================
