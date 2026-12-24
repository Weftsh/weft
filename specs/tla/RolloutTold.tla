----------------------------- MODULE RolloutTold -----------------------------
(***************************************************************************)
(* A team told once that a release broke the apps of a server of its       *)
(* (decision 0069; TellsOfRollout in crates/ports/src/tells.rs, both       *)
(* stores, and `heard` in crates/application/src/agent_updates.rs).        *)
(*                                                                         *)
(* One server runs the release rolled out and says at every claim, to      *)
(* whichever control plane it reaches, that the release broke its apps.    *)
(* Each control plane reads the rollout, and if the server is healthy      *)
(* there and within its hour, saves the rollout with the server unhealthy  *)
(* and writes the word to its team. Meanwhile other claims save the same   *)
(* record, the server's hour ends, another release is named, whose rollout *)
(* takes the record's place, a write fails, or a control plane stops. A    *)
(* save that took and whose answer was lost is a save here, and the claim  *)
(* that comes after it.                                                    *)
(*                                                                         *)
(* When a server counts as unhealthy, and who goes back, is AgentUpdate's. *)
(*                                                                         *)
(* Mode "correct": the save takes only at the revision that was read, and  *)
(* the word is written in the same step, both or neither. "split": the     *)
(* save first, the word in a step after it. "blind": the word is written   *)
(* whether or not the save took.                                           *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,
    Rollouts,   \* how many rollouts there are, one after another: keeps the model finite
    Others,     \* how many times other claims save the record: keeps it finite
    Faults,     \* how many writes fail, or control planes stop: keeps it finite
    Mode

VARIABLES
    rollout,    \* the rollout the record holds, 1 for the first
    health,     \* the server in it: "none" before it took the release, then "healthy", then "unhealthy"
    hour,       \* the server is within its hour on the release
    rev,        \* the record's revision, which every save moves on
    log,        \* log[r]: how many times the team was told of the server in rollout r
    wrong,      \* the team was told of a server that the record did not hold as unhealthy then
    seen,       \* seen[p]: what plane p read
    owed,       \* owed[p]: the rollout whose word plane p has yet to write ("split" alone), or 0
    pc,         \* pc[p]: "idle", "read" once it has read, "owes" once it saved and has yet to write the word
    others,
    faults

vars == <<rollout, health, hour, rev, log, wrong, seen, owed, pc, others, faults>>

Init ==
    /\ rollout = 1
    /\ health = "none"
    /\ hour = FALSE
    /\ rev = 1
    /\ log = [r \in 1..Rollouts |-> 0]
    /\ wrong = FALSE
    /\ seen = [p \in Planes |-> [rollout |-> 1, health |-> "none", hour |-> FALSE, rev |-> 1]]
    /\ owed = [p \in Planes |-> 0]
    /\ pc = [p \in Planes |-> "idle"]
    /\ others = 0
    /\ faults = 0

\* The server takes the release and calls in on it: its hour begins.
Takes ==
    /\ health = "none"
    /\ health' = "healthy"
    /\ hour' = TRUE
    /\ rev' = rev + 1
    /\ UNCHANGED <<rollout, log, wrong, seen, owed, pc, others, faults>>

\* Its hour ends: what it says from then on changes nothing.
HourEnds ==
    /\ hour
    /\ hour' = FALSE
    /\ UNCHANGED <<rollout, health, rev, log, wrong, seen, owed, pc, others, faults>>

\* Another server's claim, or the kill switch, saves the record.
Other ==
    /\ others < Others
    /\ others' = others + 1
    /\ rev' = rev + 1
    /\ UNCHANGED <<rollout, health, hour, log, wrong, seen, owed, pc, faults>>

\* Another release is named: its rollout takes the record's place, with nobody in it.
Named ==
    /\ rollout < Rollouts
    /\ rollout' = rollout + 1
    /\ health' = "none"
    /\ hour' = FALSE
    /\ rev' = rev + 1
    /\ UNCHANGED <<log, wrong, seen, owed, pc, others, faults>>

\* The server claims, saying that the release broke its apps, and plane p reads the rollout.
Read(p) ==
    /\ pc[p] = "idle"
    /\ health /= "none"
    /\ seen' = [seen EXCEPT ![p] = [rollout |-> rollout, health |-> health, hour |-> hour, rev |-> rev]]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<rollout, health, hour, rev, log, wrong, owed, others, faults>>

\* Whether the server turns unhealthy, by what plane p read.
Turns(p) == seen[p].health = "healthy" /\ seen[p].hour

\* Nothing to change: the server is told what it is to do.
Pass(p) ==
    /\ pc[p] = "read"
    /\ ~Turns(p)
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<rollout, health, hour, rev, log, wrong, seen, owed, others, faults>>

\* Plane p saves what it read with the server unhealthy, if nobody saved since. One that did not take reads again.
Save(p) ==
    LET took == seen[p].rev = rev
        says == IF Mode = "blind" THEN TRUE ELSE took /\ Mode /= "split"
    IN
    /\ pc[p] = "read"
    /\ Turns(p)
    /\ IF took
          THEN health' = "unhealthy" /\ rev' = rev + 1
          ELSE UNCHANGED <<health, rev>>
    /\ IF says
          THEN /\ log' = [log EXCEPT ![seen[p].rollout] = @ + 1]
               /\ wrong' = (wrong \/ rollout /= seen[p].rollout \/ health' /= "unhealthy")
          ELSE UNCHANGED <<log, wrong>>
    /\ IF took /\ Mode = "split"
          THEN owed' = [owed EXCEPT ![p] = seen[p].rollout] /\ pc' = [pc EXCEPT ![p] = "owes"]
          ELSE pc' = [pc EXCEPT ![p] = "idle"] /\ UNCHANGED owed
    /\ UNCHANGED <<rollout, hour, seen, others, faults>>

\* "split": the word of a save that took.
Write(p) ==
    /\ pc[p] = "owes"
    /\ log' = [log EXCEPT ![owed[p]] = @ + 1]
    /\ owed' = [owed EXCEPT ![p] = 0]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<rollout, health, hour, rev, wrong, seen, others, faults>>

\* A write of plane p's fails, or it stops: nothing of the step it was at is made, and nothing remembers what it owed.
Fails(p) ==
    /\ pc[p] /= "idle"
    /\ faults < Faults
    /\ faults' = faults + 1
    /\ owed' = [owed EXCEPT ![p] = 0]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<rollout, health, hour, rev, log, wrong, seen, others>>

Next ==
    \/ Takes \/ HourEnds \/ Other \/ Named
    \/ \E p \in Planes : Read(p) \/ Pass(p) \/ Save(p) \/ Write(p) \/ Fails(p)

\* The server keeps claiming, and a control plane does what it began. Nothing else has to happen.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes : WF_vars(Read(p)) /\ WF_vars(Pass(p)) /\ WF_vars(Save(p)) /\ WF_vars(Write(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ rollout \in 1..Rollouts
    /\ health \in {"none", "healthy", "unhealthy"}
    /\ hour \in BOOLEAN
    /\ rev \in Nat
    /\ log \in [1..Rollouts -> Nat]
    /\ wrong \in BOOLEAN
    /\ owed \in [Planes -> 0..Rollouts]
    /\ pc \in [Planes -> {"idle", "read", "owes"}]
    /\ others \in 0..Others
    /\ faults \in 0..Faults

\* The team is never told twice of one server and one rollout.
NeverTwice == \A r \in 1..Rollouts : log[r] <= 1

\* It is never told of a server that the rollout does not hold as unhealthy for its apps.
NeverUntrue ==
    /\ ~wrong
    /\ (log[rollout] > 0) => (health = "unhealthy")

\* A server the rollout holds as unhealthy for its apps has been told of, in the end.
HeldIsTold == \A r \in 1..Rollouts : (rollout = r /\ health = "unhealthy") ~> (log[r] > 0)

\* What a server keeps saying within its hour is taken in: it does not stay healthy there for ever.
SaidIsHeard == ~<>[](health = "healthy" /\ hour)
=============================================================================
