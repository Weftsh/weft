---------------------------- MODULE Replicas ----------------------------
(***************************************************************************)
(* Replicas of one app on one server, a rolling deploy across them, and    *)
(* replicas scaled in (decision 0035; bins/agent/src/replicas.rs, the      *)
(* router's upstreams and load report). The agent starts replicas, checks  *)
(* each is healthy, and publishes the healthy ones; production moves to    *)
(* the new revision once one of its replicas is published. The router      *)
(* reads the routing table the agent writes, matches each request to the   *)
(* revision it names, then sends it to a published replica of that         *)
(* revision (reading the newest upstreams, and counting it in flight, in   *)
(* one step). A replica leaves by being unpublished, and is stopped once   *)
(* the router has read upstreams without it and it has nothing in flight. *)
(* A revision's replicas stay published while the router may still send to *)
(* it: its table names it, or a request matched to it is not yet sent.     *)
(*                                                                         *)
(* Variant "nodrain" stops a replica as soon as it is not wanted.           *)
(* Variant "unchecked" publishes replicas once started, before the check.  *)
(* Variant "early" moves production before any new replica is published.  *)
(* Variant "lastone" unpublishes and stops any replica, the last included. *)
(* Variant "unrouted" unpublishes the old revision once production moves,  *)
(* whatever the router still routes to.                                    *)
(* Variant "tableonly" asks the router only what its table names, not what *)
(* requests it has matched and not yet sent.                               *)
(*                                                                         *)
(* Where the old revision is not up yet (OldUp FALSE: the app has just     *)
(* moved here, or its server restarted), a request matched to it waits for *)
(* its replica. A deploy may go live meanwhile, and the agent then starts  *)
(* none of the old revision's. A router that looks again (Again) matches   *)
(* such a request to what production serves by then; one that does not     *)
(* leaves it waiting for a replica that never comes.                       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Old,        \* replicas of the revision production serves at first, running and healthy
    New,        \* replicas the deploy may start
    OldUp,      \* whether they are, or production's revision has yet to start on this server
    Again,      \* whether the router matches a request again whose revision was replaced before any replica of it came
    MaxFlight,  \* requests matched to one revision, or in flight at one replica, at most
    Variant     \* "safe", "nodrain", "unchecked", "early", "lastone", "unrouted" or "tableonly"

Replicas == Old \cup New
Revs == {"old", "new"}

VARIABLES
    state,      \* state[r]: "none", "starting", "healthy", "failed" or "stopped"
    current,    \* the revision production serves, in the routing table the agent writes
    table,      \* the revision production serves in the routing table the router last read
    matched,    \* matched[v]: requests matched to revision v and not yet sent to a replica
    published,  \* the replicas the agent last told the router about
    loaded,     \* the replicas in the upstreams the router last read
    flight,     \* flight[r]: requests in flight at r
    dropped     \* a request reached a replica that was not serving, found none, or was cut off

vars == <<state, current, table, matched, published, loaded, flight, dropped>>

Of(rev) == IF rev = "old" THEN Old ELSE New
Healthy == {r \in Replicas : state[r] = "healthy"}

\* What the router's load report says it may still send to.
RouterRoutes ==
    IF Variant = "tableonly" THEN {table}
    ELSE {table} \cup {v \in Revs : matched[v] > 0}

TypeOK ==
    /\ state \in [Replicas -> {"none", "starting", "healthy", "failed", "stopped"}]
    /\ current \in Revs /\ table \in Revs
    /\ matched \in [Revs -> 0..MaxFlight]
    /\ published \subseteq Replicas /\ loaded \subseteq Replicas
    /\ flight \in [Replicas -> 0..MaxFlight]
    /\ dropped \in BOOLEAN

Init ==
    /\ state = [r \in Replicas |-> IF r \in Old /\ OldUp THEN "healthy" ELSE "none"]
    /\ current = "old"
    /\ table = "old"
    /\ matched = [v \in Revs |-> 0]
    /\ published = IF OldUp THEN Old ELSE {}
    /\ loaded = published
    /\ flight = [r \in Replicas |-> 0]
    /\ dropped = FALSE

\* The deploy starts a replica of the new revision, or the agent one of the revision production serves.
Start(r) ==
    /\ r \in New \cup Of(current) /\ state[r] = "none"
    /\ state' = [state EXCEPT ![r] = "starting"]
    /\ UNCHANGED <<current, table, matched, published, loaded, flight, dropped>>

\* Its health check passes, or it fails.
Check(r) ==
    /\ state[r] = "starting"
    /\ \E outcome \in {"healthy", "failed"} : state' = [state EXCEPT ![r] = outcome]
    /\ UNCHANGED <<current, table, matched, published, loaded, flight, dropped>>

\* Production moves to the new revision: the agent reports the build ready once it has published a replica of it,
\* and the control plane moves the alias; the agent writes the new routing table.
Switch ==
    /\ current = "old"
    /\ Variant = "early" \/ published \cap New # {}
    /\ current' = "new"
    /\ UNCHANGED <<state, table, matched, published, loaded, flight, dropped>>

\* The agent publishes the healthy replicas it runs (or, unchecked, every started one): the new revision's, and the
\* old revision's while production or the router may still send to it. One of production's may be left out:
\* scaled in.
Publish ==
    /\ LET ready(r) == IF Variant = "unchecked" THEN state[r] \in {"starting", "healthy"}
                                                ELSE state[r] = "healthy"
           keepOld == current = "old" \/ (Variant # "unrouted" /\ "old" \in RouterRoutes)
           serving == {r \in New : ready(r)} \cup {r \in Old : keepOld /\ ready(r)}
           live == serving \cap Of(current)
       IN \E out \in SUBSET live :
            /\ Cardinality(out) <= 1
            /\ Variant = "lastone" \/ out = {} \/ out # live
            /\ published' = serving \ out
    /\ UNCHANGED <<state, current, table, matched, loaded, flight, dropped>>

\* A request arrives, and the router matches it to the revision the newest routing table names.
Match ==
    /\ matched[current] < MaxFlight
    /\ table' = current
    /\ matched' = [matched EXCEPT ![current] = @ + 1]
    /\ UNCHANGED <<state, current, published, loaded, flight, dropped>>

\* It is sent to a replica of that revision in the newest upstreams, and counted in flight there, in one step.
Send(r) ==
    \E v \in Revs :
        /\ matched[v] > 0
        /\ r \in published \cap Of(v)
        /\ flight[r] < MaxFlight
        /\ matched' = [matched EXCEPT ![v] = @ - 1]
        /\ flight' = [flight EXCEPT ![r] = @ + 1]
        /\ loaded' = published
        /\ dropped' = (dropped \/ state[r] # "healthy")
        /\ UNCHANGED <<state, current, table, published>>

\* The newest upstreams have no replica of the request's revision, and none will come, for production serves another
\* (one it does serve is on its way): the request is turned away once it has waited long enough.
Nowhere(v) ==
    /\ ~Again
    /\ matched[v] > 0
    /\ published \cap Of(v) = {}
    /\ OldUp \/ v # current
    /\ matched' = [matched EXCEPT ![v] = @ - 1]
    /\ loaded' = published
    /\ dropped' = TRUE
    /\ UNCHANGED <<state, current, table, published, flight>>

\* The router looks again instead, and matches it to what the newest routing table names.
MatchAgain(v) ==
    /\ Again
    /\ matched[v] > 0
    /\ published \cap Of(v) = {}
    /\ v # current
    /\ matched[current] < MaxFlight
    /\ table' = current
    /\ matched' = [matched EXCEPT ![v] = @ - 1, ![current] = @ + 1]
    /\ UNCHANGED <<state, current, published, loaded, flight, dropped>>

Complete(r) ==
    /\ flight[r] > 0
    /\ flight' = [flight EXCEPT ![r] = @ - 1]
    /\ UNCHANGED <<state, current, table, matched, published, loaded, dropped>>

\* The router reads the newest routing table and upstreams for its load report.
Report ==
    /\ <<table, loaded>> # <<current, published>>
    /\ table' = current
    /\ loaded' = published
    /\ UNCHANGED <<state, current, matched, published, flight, dropped>>

\* The agent stops a replica it no longer wants: once unpublished, out of what the router last read, and drained
\* (or, nodrain, as soon as it is unpublished).
Stop(r) ==
    /\ state[r] \in {"healthy", "starting", "failed"}
    /\ r \notin published
    \* One of the revision production serves goes only if it failed, or is scaled in while another healthy one of
    \* that revision is loaded: never the last (the first check of this model found an agent stopping it).
    /\ \/ Variant = "lastone"
       \/ r \notin Of(current)
       \/ state[r] = "failed"
       \/ \E q \in loaded \cap Of(current) : q # r /\ state[q] = "healthy"
    /\ Variant = "nodrain" \/ (r \notin loaded /\ flight[r] = 0)
    /\ state' = [state EXCEPT ![r] = "stopped"]
    /\ dropped' = (dropped \/ flight[r] > 0)
    /\ UNCHANGED <<current, table, matched, published, loaded, flight>>

Settled ==
    /\ current = "new"
    /\ \A r \in Old : state[r] \in {"none", "stopped"}

Rest ==
    /\ Settled
    /\ UNCHANGED vars

Next ==
    \/ \E r \in Replicas : Start(r) \/ Check(r) \/ Send(r) \/ Complete(r) \/ Stop(r)
    \/ \E v \in Revs : Nowhere(v) \/ MatchAgain(v)
    \/ Switch \/ Publish \/ Match \/ Report \/ Rest

Spec == Init /\ [][Next]_vars

\* The router goes on looking, and replicas on answering.
FairSpec ==
    /\ Spec
    /\ \A v \in Revs : SF_vars(MatchAgain(v))
    /\ \A r \in Replicas : SF_vars(Send(r)) /\ WF_vars(Complete(r))

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* No request reaches a replica that is not serving, finds none to go to, or is cut off by a stop.
NoneDropped == ~dropped

\* The router only ever has healthy replicas in what it read: they were healthy when published.
RoutesOnlyHealthy == loaded \subseteq Healthy

\* The revision the router routes to always has a healthy replica published: a deploy never leaves production
\* with nowhere to go.
AlwaysServing == published \cap Of(table) \cap Healthy # {}

\* No request waits for ever on the revision before the one production serves, whether or not that ever ran here.
OldEndsWaiting == (current = "new" /\ matched["old"] > 0) ~> matched["old"] = 0
=============================================================================
