----------------------------- MODULE EdgeAddress -----------------------------
(***************************************************************************)
(* A team's edge address (decision 0086): the provider's floating address  *)
(* on two of the team's servers, the holder (to which the provider routes  *)
(* it) and the standby, failing over between them.                        *)
(*                                                                         *)
(* Servers fail and recover (their agent goes quiet, or their router       *)
(* stops), start draining, and once drained are destroyed. Control planes  *)
(* each take passes: read the record and the servers, choose the holder    *)
(* and standby from what they read (keep each that is still eligible,      *)
(* promote the standby, take the next eligible server), and write the      *)
(* record by compare-and-set; then bring the provider to the record: route *)
(* the address to the holder. A destroy reads where the provider routes    *)
(* the address and waits while it is routed to the server going and the    *)
(* record has another to take it, or the record names it. A provider       *)
(* routes an address only to servers in its own region (Near), whatever    *)
(* the record says.                                                        *)
(*                                                                         *)
(* Mode "correct": the write is judged against the servers as they stand   *)
(* (a server that started draining is never written in), and the provider *)
(* call and the destroy are each taken under the team's edge lock, so each *)
(* reads and acts as one step. "unchecked": the write is judged against    *)
(* the servers as the plane read them. "unlocked": the provider call and   *)
(* the destroy each read, then act, with anything between. "sticky": a     *)
(* pass keeps the holder it read, whatever became of it. "anyregion": a    *)
(* pass chooses servers the provider will not route the address to.        *)
(* "stuck": the destroy waits for the address to be routed elsewhere where *)
(* no server is left to take it.                                           *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Servers,
    Near,       \* the servers in the address's region
    Changes,    \* how many times servers may fail, recover or start draining: then they settle
    Mode,
    None

Phases == {"active", "draining", "gone"}

VARIABLES
    up,         \* up[s]: its agent calls and its router answers
    phase,      \* phase[s]
    budget,     \* changes to servers still to come
    holder,     \* the record: the server the address should be routed to, or None
    standby,    \* the record: the server that takes it next, or None
    provider,   \* where the provider routes the address, or None
    pc,         \* pc[p]: "idle", "read" (it has read the record), "call" (it read the holder to route to)
    seenHolder, \* seenHolder[p], seenStandby[p]: the record as plane p read it
    seenStandby,
    seenUp,     \* seenUp[p], seenPhase[p]: the servers as plane p read them
    seenPhase,
    target,     \* target[p]: the holder plane p read, to route the address to ("unlocked" only)
    going,      \* going: servers whose destroy has checked and not yet acted ("unlocked" only)
    lostWith    \* a server was destroyed with the address routed to it while another was to take it

vars == <<up, phase, budget, holder, standby, provider, pc, seenHolder, seenStandby, seenUp,
          seenPhase, target, going, lostWith>>

Init ==
    /\ up = [s \in Servers |-> TRUE]
    /\ phase = [s \in Servers |-> "active"]
    /\ budget = Changes
    /\ \E h \in Servers, b \in Servers :
        /\ h # b /\ h \in Near
        /\ b \in Near \/ Mode = "anyregion"
        /\ holder = h /\ standby = b /\ provider = h
    /\ pc = [p \in Planes |-> "idle"]
    /\ seenHolder = [p \in Planes |-> None]
    /\ seenStandby = [p \in Planes |-> None]
    /\ seenUp = [p \in Planes |-> [s \in Servers |-> TRUE]]
    /\ seenPhase = [p \in Planes |-> [s \in Servers |-> "active"]]
    /\ target = [p \in Planes |-> None]
    /\ going = {}
    /\ lostWith = FALSE

serverVars == <<up, phase, budget>>
planeVars == <<pc, seenHolder, seenStandby, seenUp, seenPhase, target>>

-----------------------------------------------------------------------------
(* Servers *)

Fail(s) ==
    /\ budget > 0 /\ up[s] /\ phase[s] # "gone"
    /\ up' = [up EXCEPT ![s] = FALSE]
    /\ budget' = budget - 1
    /\ UNCHANGED <<phase, holder, standby, provider, planeVars, going, lostWith>>

Recover(s) ==
    /\ budget > 0 /\ ~up[s] /\ phase[s] # "gone"
    /\ up' = [up EXCEPT ![s] = TRUE]
    /\ budget' = budget - 1
    /\ UNCHANGED <<phase, holder, standby, provider, planeVars, going, lostWith>>

\* A person drains it, the autoscaler scales in, or it is labelled away from production.
Drain(s) ==
    /\ budget > 0 /\ phase[s] = "active"
    /\ phase' = [phase EXCEPT ![s] = "draining"]
    /\ budget' = budget - 1
    /\ UNCHANGED <<up, holder, standby, provider, planeVars, going, lostWith>>

Named(s) == s = holder \/ s = standby

\* The machine is deleted at the provider; an address routed to it is routed nowhere afterwards.
Gone(s) ==
    /\ phase' = [phase EXCEPT ![s] = "gone"]
    /\ provider' = IF provider = s THEN None ELSE provider
    /\ lostWith' = (lostWith \/ (provider = s /\ holder # None))

\* The address is routed to it no more, or no server is left to take it over from s, which then waits until no name
\* leads there: EdgeGivenBack.tla.
Free(s) == ~Named(s) /\ (provider # s \/ (holder = None /\ Mode # "stuck"))

\* Under the edge lock: read where the address is routed, and delete the machine when it may go.
Destroy(s) ==
    /\ Mode # "unlocked"
    /\ phase[s] = "draining" /\ Free(s)
    /\ Gone(s)
    /\ UNCHANGED <<up, budget, holder, standby, planeVars, going>>

\* Without it: the check, then the delete, as two steps.
DestroyChecks(s) ==
    /\ Mode = "unlocked"
    /\ phase[s] = "draining" /\ s \notin going /\ Free(s)
    /\ going' = going \cup {s}
    /\ UNCHANGED <<serverVars, holder, standby, provider, planeVars, lostWith>>

DestroyActs(s) ==
    /\ s \in going
    /\ going' = going \ {s}
    /\ Gone(s)
    /\ UNCHANGED <<up, budget, holder, standby, planeVars>>

-----------------------------------------------------------------------------
(* Control planes *)

Read(p) ==
    /\ pc[p] = "idle"
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ seenHolder' = [seenHolder EXCEPT ![p] = holder]
    /\ seenStandby' = [seenStandby EXCEPT ![p] = standby]
    /\ seenUp' = [seenUp EXCEPT ![p] = up]
    /\ seenPhase' = [seenPhase EXCEPT ![p] = phase]
    /\ UNCHANGED <<serverVars, holder, standby, provider, target, going, lostWith>>

Eligible(u, ph) == {s \in Servers : u[s] /\ ph[s] = "active" /\ (s \in Near \/ Mode = "anyregion")}

\* The first of `among` in a fixed order (placement's order: most free memory first).
First(among) == IF among = {} THEN None ELSE CHOOSE s \in among : TRUE

Chosen(p) ==
    LET e == Eligible(seenUp[p], seenPhase[p])
        h == IF seenHolder[p] \in e \/ (Mode = "sticky" /\ seenHolder[p] # None) THEN seenHolder[p]
             ELSE IF seenStandby[p] \in e THEN seenStandby[p]
             ELSE First(e)
        b == IF seenStandby[p] \in e \ {h} THEN seenStandby[p] ELSE First(e \ {h})
    IN <<h, b>>

\* Each server a write names must be active, as the servers stand or as the plane read them.
Writable(p, s) ==
    s = None \/ (IF Mode = "unchecked" THEN seenPhase[p][s] ELSE phase[s]) = "active"

\* The compare-and-set: written only when the record is as the plane read it.
Decide(p) ==
    /\ pc[p] = "read"
    /\ LET c == Chosen(p) IN
        IF /\ holder = seenHolder[p] /\ standby = seenStandby[p]
           /\ c # <<holder, standby>>
           /\ Writable(p, c[1]) /\ Writable(p, c[2])
        THEN /\ holder' = c[1] /\ standby' = c[2]
        ELSE UNCHANGED <<holder, standby>>
    /\ pc' = [pc EXCEPT ![p] = "call"]
    /\ target' = [target EXCEPT ![p] = holder']
    /\ UNCHANGED <<serverVars, provider, seenHolder, seenStandby, seenUp, seenPhase, going, lostWith>>

\* The provider routes the address to a machine it still has, in the address's region.
Route(to) == IF to # None /\ phase[to] # "gone" /\ to \in Near THEN to ELSE provider

\* Under the edge lock: read the holder, and route the address to it.
Reconcile(p) ==
    /\ pc[p] = "call"
    /\ provider' = IF Mode = "unlocked" THEN Route(target[p]) ELSE Route(holder)
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<serverVars, holder, standby, seenHolder, seenStandby, seenUp, seenPhase, target,
                   going, lostWith>>

-----------------------------------------------------------------------------
Next ==
    \/ \E s \in Servers :
        Fail(s) \/ Recover(s) \/ Drain(s) \/ Destroy(s) \/ DestroyChecks(s) \/ DestroyActs(s)
    \/ \E p \in Planes : Read(p) \/ Decide(p) \/ Reconcile(p)

Fairness ==
    /\ \A p \in Planes : WF_vars(Read(p)) /\ WF_vars(Decide(p)) /\ WF_vars(Reconcile(p))
    /\ \A s \in Servers : WF_vars(Destroy(s))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
TypeOK ==
    /\ up \in [Servers -> BOOLEAN]
    /\ phase \in [Servers -> Phases]
    /\ budget \in 0..Changes
    /\ holder \in Servers \cup {None} /\ standby \in Servers \cup {None}
    /\ provider \in Servers \cup {None}
    /\ pc \in [Planes -> {"idle", "read", "call"}]
    /\ going \subseteq Servers
    /\ lostWith \in BOOLEAN

\* The holder and the standby are two servers.
TwoServers == holder = None \/ holder # standby

\* The record never names a server that has been destroyed.
NamesNoGone == /\ holder = None \/ phase[holder] # "gone"
               /\ standby = None \/ phase[standby] # "gone"

\* No server is destroyed while the provider routes the address to it and another is to take it: the address moves first.
MovedFirst == ~lostWith

AnyEligible == Eligible(up, phase) \cap Near # {}

RoutedWell == provider # None /\ provider \in Eligible(up, phase)

\* Once servers settle, the address ends up routed to a server that is up and active, while there is one.
Converges == <>[](AnyEligible => RoutedWell)

\* A server on its way out is destroyed in the end, the last one too: until then it is billed.
DrainedGoes == \A s \in Servers : phase[s] = "draining" ~> phase[s] = "gone"

=============================================================================
