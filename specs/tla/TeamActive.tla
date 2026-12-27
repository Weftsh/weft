----------------------------- MODULE TeamActive -----------------------------
(***************************************************************************)
(* The event that says a team still runs an app, once a UTC day (decision  *)
(* 0028; crates/application/src/team_active.rs and                         *)
(* bins/control-plane/src/team_active.rs).                                 *)
(*                                                                         *)
(* Several control planes look at one team again and again, with no lock   *)
(* between them. A look reads whether the team is active and which day it  *)
(* is, takes that day in the store in one insert-if-absent, and sends the  *)
(* event, which carries the day it is sent on. Any step may come late:     *)
(* another control plane's steps, midnight, or the store's own dropping of *)
(* what was taken a day ago may fall between two of them. A control plane  *)
(* may stop at any step and start again, knowing nothing of before. A send *)
(* may fail, and is not tried again.                                       *)
(*                                                                         *)
(* Variant "memory" keeps what was sent in the process alone.              *)
(* Variant "twosteps" looks whether the day is taken, then writes it.      *)
(* Variant "late" sends after midnight what it took the day before.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,     \* control planes on one store
    Last,       \* the last day looked at; days are 1..Last
    MaxStops,   \* how often a control plane stops and starts again, in all
    Variant     \* "safe", "memory", "twosteps" or "late"

VARIABLES
    day,        \* the UTC day it is
    active,     \* whether the team has a live app or a plan that is on
    kept,       \* the days taken, as the store holds them
    phase,      \* phase[p]: where p's look is
    looked,     \* looked[p]: the day p's look is for
    known,      \* known[p]: the days p remembers taking, gone when it stops
    sent,       \* sent[d]: how many events carry day d
    lost,       \* the days that were taken and whose event did not go out
    stops       \* how often a control plane has stopped

vars == <<day, active, kept, phase, looked, known, sent, lost, stops>>

Days == 1..Last

TypeOK ==
    /\ day \in Days
    /\ active \in BOOLEAN
    /\ kept \subseteq Days
    /\ phase \in [Planes -> {"idle", "read", "free", "taken"}]
    /\ looked \in [Planes -> Days]
    /\ known \in [Planes -> SUBSET Days]
    /\ sent \in [Days -> Nat]
    /\ lost \subseteq Days
    /\ stops \in 0..MaxStops

Init ==
    /\ day = 1
    /\ active \in BOOLEAN
    /\ kept = {}
    /\ phase = [p \in Planes |-> "idle"]
    /\ looked = [p \in Planes |-> 1]
    /\ known = [p \in Planes |-> {}]
    /\ sent = [d \in Days |-> 0]
    /\ lost = {}
    /\ stops = 0

\* p reads the team's apps and plan, and the clock. Of a team that is not active nothing is taken.
Look(p) ==
    /\ phase[p] = "idle"
    /\ active
    /\ phase' = [phase EXCEPT ![p] = "read"]
    /\ looked' = [looked EXCEPT ![p] = day]
    /\ UNCHANGED <<day, active, kept, known, sent, lost, stops>>

\* p takes the day in one step, or finds it taken and is done. The code reads first which teams' days are taken and asks
\* for none of those: the second branch, come to sooner, as a day once taken stays so while it lasts.
Take(p) ==
    /\ Variant \in {"safe", "late"}
    /\ phase[p] = "read"
    /\ phase' = [phase EXCEPT ![p] = IF looked[p] \in kept THEN "idle" ELSE "taken"]
    /\ kept' = kept \cup {looked[p]}
    /\ UNCHANGED <<day, active, looked, known, sent, lost, stops>>

\* Memory: p asks itself alone whether it took the day.
Recall(p) ==
    /\ Variant = "memory"
    /\ phase[p] = "read"
    /\ phase' = [phase EXCEPT ![p] = IF looked[p] \in known[p] THEN "idle" ELSE "taken"]
    /\ known' = [known EXCEPT ![p] = @ \cup {looked[p]}]
    /\ UNCHANGED <<day, active, kept, looked, sent, lost, stops>>

\* Two steps: p sees the day free ...
See(p) ==
    /\ Variant = "twosteps"
    /\ phase[p] = "read"
    /\ phase' = [phase EXCEPT ![p] = IF looked[p] \in kept THEN "idle" ELSE "free"]
    /\ UNCHANGED <<day, active, kept, looked, known, sent, lost, stops>>

\* ... and writes that it is taken later, whatever happened in between.
Write(p) ==
    /\ phase[p] = "free"
    /\ phase' = [phase EXCEPT ![p] = "taken"]
    /\ kept' = kept \cup {looked[p]}
    /\ UNCHANGED <<day, active, looked, known, sent, lost, stops>>

\* p sends the event, which carries today, or fails to and leaves it. If the day p took is over, it sends nothing.
Send(p) ==
    /\ phase[p] = "taken"
    /\ phase' = [phase EXCEPT ![p] = "idle"]
    /\ \/ /\ looked[p] = day \/ Variant = "late"
          /\ sent' = [sent EXCEPT ![day] = @ + 1]
          /\ UNCHANGED lost
       \/ /\ lost' = lost \cup {looked[p]}
          /\ UNCHANGED sent
    /\ UNCHANGED <<day, active, kept, looked, known, stops>>

\* p stops where it stands and starts again.
Stop(p) ==
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ phase' = [phase EXCEPT ![p] = "idle"]
    /\ known' = [known EXCEPT ![p] = {}]
    /\ lost' = IF phase[p] = "taken" THEN lost \cup {looked[p]} ELSE lost
    /\ UNCHANGED <<day, active, kept, looked, sent>>

\* The store drops what was taken 24 hours ago, so on a later day.
Forget(d) ==
    /\ d \in kept
    /\ d < day
    /\ kept' = kept \ {d}
    /\ UNCHANGED <<day, active, phase, looked, known, sent, lost, stops>>

Midnight ==
    /\ day < Last
    /\ day' = day + 1
    /\ UNCHANGED <<active, kept, phase, looked, known, sent, lost, stops>>

\* The team's first app goes live, its last one goes, its plan starts or ends.
Change ==
    /\ active' = ~active
    /\ UNCHANGED <<day, kept, phase, looked, known, sent, lost, stops>>

Step(p) == Look(p) \/ Take(p) \/ Recall(p) \/ See(p) \/ Write(p) \/ Send(p)

Next ==
    \/ \E p \in Planes : Step(p) \/ Stop(p)
    \/ \E d \in Days : Forget(d)
    \/ Midnight
    \/ Change

Spec == Init /\ [][Next]_vars /\ WF_vars(Midnight) /\ \A p \in Planes : WF_vars(Step(p))

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* However many control planes look, stop and start again, no two events of the team carry one day.
AtMostOneADay == \A d \in Days : sent[d] <= 1

\* A team that is active and stays so is heard of that day, unless what took the day stopped or could not send.
HeardOf == (<>[]active) => <>(sent[Last] = 1 \/ Last \in lost)
=============================================================================
