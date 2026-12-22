---------------------------- MODULE AgentRelease ----------------------------
(***************************************************************************)
(* Which release the agents' rollout is of (decision 0069,                 *)
(* crates/application/src/agent_updates.rs), where `AgentUpdate` takes one *)
(* release as given. Each control plane names one, and the first claim it  *)
(* hears puts that release's rollout in place. There is one rollout,       *)
(* in one record, which every control plane reads and then writes back by  *)
(* compare-and-set: a control plane that names another release than the     *)
(* record's starts its own in its place, once. After that it knows its     *)
(* release was in the record, so another release there was named after its  *)
(* own, and it hears claims for that one. A halted rollout is over once    *)
(* another release takes its place, so naming its release again after that *)
(* starts it afresh, and starting a control plane that names the same one  *)
(* does not.                                                               *)
(*                                                                         *)
(* Control planes may run at once, as when one replaces another; a control *)
(* plane started again is another here. The kill switch may be pressed on  *)
(* any of them at any moment.                                              *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Names,      \* the release each control plane names
    GivesWay,   \* FALSE: a control plane puts its own release back whatever took its place
    Replaces    \* FALSE: a release no server has to move to leaves the record as it was, as before 22 December 2026

VARIABLES
    rec,        \* the rollout: its release, whether it is halted, the naming that started it, and its revision
    snap,       \* what each control plane last read of it, and whether its own release had been there by then
    named,      \* when each control plane's release was first in the record: first, second and so on; 0 before
    order,      \* how many control planes have named theirs, and the releases of the last two that did
    halts       \* how many had when each release was last halted

vars == <<rec, snap, named, order, halts>>

Releases == {Names[p] : p \in Planes}
Nobody == "nobody"
None == [release |-> Nobody, halted |-> FALSE, by |-> 0, rev |-> 0]
Unread == [rec |-> None, knew |-> FALSE, read |-> FALSE]

Init ==
    /\ rec = None
    /\ snap = [p \in Planes |-> Unread]
    /\ named = [p \in Planes |-> 0]
    /\ order = [count |-> 0, last |-> Nobody, before |-> Nobody]
    /\ halts = [r \in Releases |-> 0]

\* Which naming p's is, or would be.
Nth(p) == IF named[p] > 0 THEN named[p] ELSE order.count + 1

Named(p) ==
    /\ named' = [named EXCEPT ![p] = Nth(p)]
    /\ order' = IF named[p] > 0 THEN order
                ELSE [count |-> order.count + 1, last |-> Names[p], before |-> order.last]

\* Whether its release has been in the record is looked up before the record is.
Read(p) ==
    /\ ~snap[p].read
    /\ snap' = [snap EXCEPT ![p] = [rec |-> rec, knew |-> named[p] > 0, read |-> TRUE]]
    /\ IF rec.release = Names[p] THEN Named(p) ELSE UNCHANGED <<named, order>>
    /\ UNCHANGED <<rec, halts>>

\* The rollout p works on, from what it read: the one there, or one of its own in its place.
Current(p) ==
    LET s == snap[p] IN
    IF s.rec.release = Names[p] \/ (GivesWay /\ s.knew)
    THEN s.rec
    ELSE [release |-> Names[p], halted |-> FALSE, by |-> Nth(p), rev |-> s.rec.rev]

Save(p, rollout) ==
    /\ snap' = [snap EXCEPT ![p] = Unread]
    /\ IF rec.rev = snap[p].rec.rev
       THEN rec' = [rollout EXCEPT !.rev = @ + 1] /\ Named(p)
       ELSE UNCHANGED <<rec, named, order>>

\* p hears a claim. No server has to move here: what one that does would change of the rollout is `AgentUpdate`'s.
Hear(p) ==
    /\ snap[p].read
    /\ IF Current(p) = snap[p].rec
       THEN snap' = [snap EXCEPT ![p] = Unread] /\ UNCHANGED <<rec, named, order>>
       ELSE Save(p, IF Replaces THEN Current(p) ELSE snap[p].rec)
    /\ UNCHANGED halts

\* The kill switch is pressed on p.
Halt(p) ==
    LET rollout == Current(p) IN
    /\ snap[p].read
    /\ ~rollout.halted
    /\ Save(p, [rollout EXCEPT !.halted = TRUE])
    /\ halts' = IF rec' = rec THEN halts ELSE [halts EXCEPT ![rollout.release] = order'.count]

Next == \E p \in Planes : Read(p) \/ Hear(p) \/ Halt(p)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ rec.release \in Releases \cup {Nobody}
    /\ rec.halted \in BOOLEAN
    /\ named \in [Planes -> 0..order.count]
    /\ order.count \in 0..Cardinality(Planes)

\* The rollout is of the release named last, whoever hears a claim after that.
NamedLastWins == order.count > 0 => rec.release = order.last

\* A release starts afresh once another was named and then it again, halted before or not.
NamedAgainStartsAfresh ==
    (order.count > 1 /\ order.last # order.before) => rec.by = order.count

\* A halted release runs again only if a control plane named it after the halt, and not because one that named it
\* before is still there or one that names it is started.
HaltStands ==
    (rec.release # Nobody /\ ~rec.halted) => rec.by > halts[rec.release]
=============================================================================
