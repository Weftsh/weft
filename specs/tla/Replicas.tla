---------------------------- MODULE Replicas ----------------------------
(***************************************************************************)
(* Replicas of one app on one server, a rolling deploy across them, and    *)
(* replicas scaled in (decision 0035; bins/agent/src/replicas.rs, the      *)
(* router's upstreams). The agent starts replicas, checks each is healthy, *)
(* and publishes the healthy replicas of the revision production serves;  *)
(* the router loads what was published a step later and sends each        *)
(* request to a replica it has loaded. A replica leaves by being          *)
(* unpublished, and is stopped once the router has loaded a publication   *)
(* without it and it has no request in flight. Production moves to the    *)
(* new revision once one of its replicas is healthy.                       *)
(*                                                                         *)
(* Variant "nodrain" stops a replica as soon as it is not wanted.           *)
(* Variant "unchecked" publishes replicas once started, before the check.  *)
(* Variant "early" moves production before any new replica is healthy.     *)
(* Variant "lastone" stops any unpublished replica, the last one included.  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Old,        \* replicas of the revision production serves at first, running and healthy
    New,        \* replicas the deploy may start
    MaxFlight,  \* requests in flight at one replica, at most
    Variant     \* "safe", "nodrain", "unchecked", "early" or "lastone"

Replicas == Old \cup New

VARIABLES
    state,      \* state[r]: "none", "starting", "healthy", "failed" or "stopped"
    current,    \* the revision production serves: "old" or "new"
    published,  \* the replicas the agent last told the router about
    loaded,     \* the replicas the router sends to
    flight,     \* flight[r]: requests in flight at r
    dropped     \* a request reached a replica that was not serving, or was cut off

vars == <<state, current, published, loaded, flight, dropped>>

Of(rev) == IF rev = "old" THEN Old ELSE New
Healthy == {r \in Replicas : state[r] = "healthy"}

TypeOK ==
    /\ state \in [Replicas -> {"none", "starting", "healthy", "failed", "stopped"}]
    /\ current \in {"old", "new"}
    /\ published \subseteq Replicas /\ loaded \subseteq Replicas
    /\ flight \in [Replicas -> 0..MaxFlight]
    /\ dropped \in BOOLEAN

Init ==
    /\ state = [r \in Replicas |-> IF r \in Old THEN "healthy" ELSE "none"]
    /\ current = "old"
    /\ published = Old
    /\ loaded = Old
    /\ flight = [r \in Replicas |-> 0]
    /\ dropped = FALSE

\* The deploy starts a replica of the new revision.
Start(r) ==
    /\ r \in New /\ state[r] = "none"
    /\ state' = [state EXCEPT ![r] = "starting"]
    /\ UNCHANGED <<current, published, loaded, flight, dropped>>

\* Its health check passes, or it fails.
Check(r) ==
    /\ state[r] = "starting"
    /\ \E outcome \in {"healthy", "failed"} : state' = [state EXCEPT ![r] = outcome]
    /\ UNCHANGED <<current, published, loaded, flight, dropped>>

\* Production moves to the new revision (the control plane's alias, when the build is ready).
Switch ==
    /\ current = "old"
    /\ Variant = "early" \/ \E r \in New : state[r] = "healthy"
    /\ current' = "new"
    /\ UNCHANGED <<state, published, loaded, flight, dropped>>

\* The agent publishes the replicas the router may send to: the current revision's healthy ones (or, unchecked,
\* every started one). One healthy replica of the current revision may be left out: scaled in.
Publish ==
    /\ LET serving == {r \in Of(current) : IF Variant = "unchecked" THEN state[r] \in {"starting", "healthy"}
                                                                     ELSE state[r] = "healthy"}
       IN \E out \in SUBSET serving :
            /\ Cardinality(out) <= 1
            /\ out = {} \/ out # serving
            /\ published' = serving \ out
    /\ UNCHANGED <<state, current, loaded, flight, dropped>>

\* The router loads what was published.
Load ==
    /\ loaded # published
    /\ loaded' = published
    /\ UNCHANGED <<state, current, published, flight, dropped>>

\* A request arrives and the router sends it to a replica it has loaded.
Arrive(r) ==
    /\ r \in loaded /\ flight[r] < MaxFlight
    /\ flight' = [flight EXCEPT ![r] = @ + 1]
    /\ dropped' = (dropped \/ state[r] # "healthy")
    /\ UNCHANGED <<state, current, published, loaded>>

Complete(r) ==
    /\ flight[r] > 0
    /\ flight' = [flight EXCEPT ![r] = @ - 1]
    /\ UNCHANGED <<state, current, published, loaded, dropped>>

\* The agent stops a replica it no longer wants: once unpublished, out of what the router has loaded, and
\* drained (or, nodrain, as soon as it is unpublished).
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
    /\ dropped' = (dropped \/ flight[r] > 0 \/ r \in loaded)
    /\ UNCHANGED <<current, published, loaded, flight>>

Settled ==
    /\ current = "new"
    /\ \A r \in Old : state[r] = "stopped"

Rest ==
    /\ Settled
    /\ UNCHANGED vars

Next ==
    \/ \E r \in Replicas : Start(r) \/ Check(r) \/ Arrive(r) \/ Complete(r) \/ Stop(r)
    \/ Switch \/ Publish \/ Load \/ Rest

Spec == Init /\ [][Next]_vars

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* No request reaches a replica that is not serving, and none is cut off by a stop.
NoneDropped == ~dropped

\* The router only ever sends to healthy replicas: what it has loaded was healthy when published.
RoutesOnlyHealthy == loaded \subseteq Healthy

\* There is always somewhere to send a request: a deploy never leaves production with no replica.
AlwaysServing == loaded # {} /\ loaded \cap Healthy # {}
=============================================================================
