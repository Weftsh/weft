------------------------------ MODULE Allowance ------------------------------
(***************************************************************************)
(* How many projects, or servers, a team may add in any day on a hosted    *)
(* control plane (decision 0088; AllowanceStore::take and give_back,       *)
(* crates/ports/src/allowance.rs).                                         *)
(*                                                                         *)
(* Control planes add things for the same team at once: each takes a slot  *)
(* in the team's allowance, then makes the thing, or gives the slot back   *)
(* when what it was for is refused after all (a name taken, a host Weft    *)
(* cannot reach). A plane may stop between the two and never do either.    *)
(* Things made are removed whenever the team likes, and time passes.       *)
(*                                                                         *)
(* Mode "correct": the store counts the slots taken in the window and      *)
(* writes one more as one step under one lock, and a slot stays taken when *)
(* what was made is removed. "unlocked": a plane counts, then writes in a  *)
(* later step. "existing": the count is of what is there now and still on  *)
(* its way, so removing a thing frees its slot.                            *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Ids,        \* the things that may be added, each once
    Allowance,  \* how many may be added in any window
    Window,     \* how many ticks of the clock a window is
    MaxTime,    \* how far the clock runs in a check
    Mode

VARIABLES
    now,        \* the clock
    taken,      \* the slots the store holds: what was added, or is on its way
    at,         \* at[s]: when slot s was taken
    ever,       \* every thing made, removed or not
    there,      \* the things made and not removed
    seen,       \* seen[p]: the count plane p read, in mode "unlocked"
    pc,         \* pc[p]: "idle", "read" (counted, mode "unlocked") or "took" (holds a slot)
    holds       \* holds[p]: the id plane p is adding

vars == <<now, taken, at, ever, there, seen, pc, holds>>

None == "none"

Init ==
    /\ now = 0
    /\ taken = {}
    /\ at = [s \in Ids |-> 0]
    /\ ever = {}
    /\ there = {}
    /\ seen = [p \in Planes |-> 0]
    /\ pc = [p \in Planes |-> "idle"]
    /\ holds = [p \in Planes |-> None]

\* The ids no plane has used yet.
Fresh == Ids \ (taken \cup ever \cup {holds[p] : p \in Planes})

\* What the store counts: the slots taken in the window, or (mode "existing") what is there and on its way.
InWindow(S) == {s \in S : now < at[s] + Window}
Counted ==
    IF Mode = "existing"
        THEN InWindow(there \cup {holds[p] : p \in {q \in Planes : pc[q] = "took"}})
        ELSE InWindow(taken)

\* The store takes a slot for plane p: one step under the lock.
Take(p, s) ==
    /\ Mode # "unlocked"
    /\ pc[p] = "idle"
    /\ s \in Fresh
    /\ Cardinality(Counted) < Allowance
    /\ taken' = taken \cup {s}
    /\ at' = [at EXCEPT ![s] = now]
    /\ pc' = [pc EXCEPT ![p] = "took"]
    /\ holds' = [holds EXCEPT ![p] = s]
    /\ UNCHANGED <<now, ever, there, seen>>

\* Mode "unlocked": a plane counts ...
Read(p) ==
    /\ Mode = "unlocked"
    /\ pc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = Cardinality(Counted)]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<now, taken, at, ever, there, holds>>

\* ... and writes in a later step, if the count it read was under the allowance.
Write(p, s) ==
    /\ pc[p] = "read"
    /\ s \in Fresh
    /\ seen[p] < Allowance
    /\ taken' = taken \cup {s}
    /\ at' = [at EXCEPT ![s] = now]
    /\ pc' = [pc EXCEPT ![p] = "took"]
    /\ holds' = [holds EXCEPT ![p] = s]
    /\ UNCHANGED <<now, ever, there, seen>>

\* The count stood in the way: the plane refuses the request.
Refuse(p) ==
    /\ pc[p] = "read"
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<now, taken, at, ever, there, seen, holds>>

\* What the slot was for is made.
Make(p) ==
    /\ pc[p] = "took"
    /\ ever' = ever \cup {holds[p]}
    /\ there' = there \cup {holds[p]}
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ holds' = [holds EXCEPT ![p] = None]
    /\ UNCHANGED <<now, taken, at, seen>>

\* What the slot was for is refused after all: the slot goes back.
GiveBack(p) ==
    /\ pc[p] = "took"
    /\ taken' = taken \ {holds[p]}
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ holds' = [holds EXCEPT ![p] = None]
    /\ UNCHANGED <<now, at, ever, there, seen>>

\* The plane stops between the two: the slot stays taken, and nothing is made.
Stop(p) ==
    /\ pc[p] = "took"
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ holds' = [holds EXCEPT ![p] = None]
    /\ UNCHANGED <<now, taken, at, ever, there, seen>>

Remove(s) ==
    /\ s \in there
    /\ there' = there \ {s}
    /\ UNCHANGED <<now, taken, at, ever, seen, pc, holds>>

Tick ==
    /\ now < MaxTime
    /\ now' = now + 1
    /\ UNCHANGED <<taken, at, ever, there, seen, pc, holds>>

Next ==
    \/ \E p \in Planes :
        \/ Read(p) \/ Refuse(p) \/ Make(p) \/ GiveBack(p) \/ Stop(p)
        \/ \E s \in Ids : Take(p, s) \/ Write(p, s)
    \/ \E s \in Ids : Remove(s)
    \/ Tick

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ now \in 0..MaxTime
    /\ taken \subseteq Ids /\ ever \subseteq Ids /\ there \subseteq ever
    /\ at \in [Ids -> 0..MaxTime]
    /\ seen \in [Planes -> Nat]
    /\ pc \in [Planes -> {"idle", "read", "took"}]
    /\ holds \in [Planes -> Ids \cup {None}]

\* Nothing is made without a slot, and only what a slot was taken for.
MadeUnderASlot == ever \subseteq taken

\* No team adds more than its allowance in any window, however it removes what it added.
NeverPastAllowance == Cardinality({s \in ever : now < at[s] + Window}) <= Allowance
=============================================================================
