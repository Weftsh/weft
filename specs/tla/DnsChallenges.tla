---------------------------- MODULE DnsChallenges ----------------------------
(***************************************************************************)
(* The values of an ACME DNS-01 challenge (decision 0101): the routers of  *)
(* several servers prove the same wildcard, `*.<previews domain>`, at the  *)
(* same name, `_acme-challenge.<previews domain>`, each with a value of   *)
(* its own, which ACME allows side by side (RFC 8555, 8.4).                *)
(*                                                                         *)
(* A router stores its value with the control plane (through its agent),  *)
(* waits until the value is published, has the authority check it, and   *)
(* then takes it back out of the store. A router may die on the way: its  *)
(* value stays stored until its lease runs out (`Expire`), ten minutes,   *)
(* well past the 90 seconds an order waits for the authority, so a live   *)
(* router's value never runs out under it.                                *)
(*                                                                         *)
(* Every control plane brings the published values to the stored ones as  *)
(* a loop, with no lock between planes, as names are (`Names.tla`): a pass *)
(* reads what is published, then what is stored, and then adds each value *)
(* it saw stored but not published and removes each it saw published but  *)
(* not stored, one at a time. A pass can be stale: another plane may have  *)
(* published since it read.                                               *)
(*                                                                         *)
(* What is claimed: while the authority may check a router's value, it is  *)
(* published (a stale pass never takes it down); nothing is published that *)
(* no router stored; and once routers are done, nothing stays published.   *)
(*                                                                         *)
(* Exact = TRUE: a pass sets the name's values to exactly what it read as  *)
(* stored, as names are set, so a stale pass takes down a value another   *)
(* plane published for a router the authority is checking. NoWait = TRUE: *)
(* a router has the authority check as soon as its value is stored.       *)
(***************************************************************************)
EXTENDS FiniteSets

CONSTANTS
    Routers,  \* each proves the name once, with a value of its own: its name
    Planes,   \* control planes, each running the loop
    Exact,
    NoWait

VARIABLES
    stored,     \* the values the control planes' store holds for the name
    published,  \* the values DNS answers for the name
    rpc,        \* rpc[r]: "idle", "stored", "checking", "done", "dead" or "gone"
    ppc,        \* ppc[p]: "idle", "read" (has read what is published) or "write"
    seen,       \* seen[p]: what p read as published
    adds,       \* adds[p]: the values p will add, during "write"
    removes     \* removes[p]: the values p will remove, during "write"

vars == <<stored, published, rpc, ppc, seen, adds, removes>>

Init ==
    /\ stored = {}
    /\ published = {}
    /\ rpc = [r \in Routers |-> "idle"]
    /\ ppc = [p \in Planes |-> "idle"]
    /\ seen = [p \in Planes |-> {}]
    /\ adds = [p \in Planes |-> {}]
    /\ removes = [p \in Planes |-> {}]

TypeOK ==
    /\ stored \subseteq Routers
    /\ published \subseteq Routers
    /\ rpc \in [Routers -> {"idle", "stored", "checking", "done", "dead", "gone"}]
    /\ ppc \in [Planes -> {"idle", "read", "write"}]

(* ----------------------------- routers ----------------------------------- *)

Store(r) ==
    /\ rpc[r] = "idle"
    /\ stored' = stored \cup {r}
    /\ rpc' = [rpc EXCEPT ![r] = "stored"]
    /\ UNCHANGED <<published, ppc, seen, adds, removes>>

\* The control plane answers once the value is published; then the router has the authority check it.
Check(r) ==
    /\ rpc[r] = "stored"
    /\ NoWait \/ r \in published
    /\ rpc' = [rpc EXCEPT ![r] = "checking"]
    /\ UNCHANGED <<stored, published, ppc, seen, adds, removes>>

\* The authority has answered: the router takes its value back out of the store.
Done(r) ==
    /\ rpc[r] = "checking"
    /\ stored' = stored \ {r}
    /\ rpc' = [rpc EXCEPT ![r] = "done"]
    /\ UNCHANGED <<published, ppc, seen, adds, removes>>

Die(r) ==
    /\ rpc[r] \in {"stored", "checking"}
    /\ rpc' = [rpc EXCEPT ![r] = "dead"]
    /\ UNCHANGED <<stored, published, ppc, seen, adds, removes>>

\* A dead router's lease runs out, and the store lets its value go.
Expire(r) ==
    /\ rpc[r] = "dead"
    /\ stored' = stored \ {r}
    /\ rpc' = [rpc EXCEPT ![r] = "gone"]
    /\ UNCHANGED <<published, ppc, seen, adds, removes>>

(* ------------------------------ planes ----------------------------------- *)

ReadPublished(p) ==
    /\ ppc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = published]
    /\ ppc' = [ppc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<stored, published, rpc, adds, removes>>

ReadStored(p) ==
    /\ ppc[p] = "read"
    \* Exact: what was read as stored is what the name will be set to, in one write, if it differs from what was seen.
    /\ IF Exact
       THEN /\ adds' = [adds EXCEPT ![p] = stored]
            /\ removes' = [removes EXCEPT ![p] = {}]
            /\ ppc' = [ppc EXCEPT ![p] = IF stored = seen[p] THEN "idle" ELSE "write"]
       ELSE /\ adds' = [adds EXCEPT ![p] = stored \ seen[p]]
            /\ removes' = [removes EXCEPT ![p] = seen[p] \ stored]
            /\ ppc' = [ppc EXCEPT ![p] = "write"]
    /\ UNCHANGED <<stored, published, rpc, seen>>

SetExactly(p) ==
    /\ Exact
    /\ ppc[p] = "write"
    /\ published' = adds[p]
    /\ adds' = [adds EXCEPT ![p] = {}]
    /\ ppc' = [ppc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<stored, rpc, seen, removes>>

Add(p) ==
    /\ ~Exact
    /\ ppc[p] = "write"
    /\ \E v \in adds[p]:
        /\ published' = published \cup {v}
        /\ adds' = [adds EXCEPT ![p] = @ \ {v}]
    /\ UNCHANGED <<stored, rpc, ppc, seen, removes>>

Remove(p) ==
    /\ ~Exact
    /\ ppc[p] = "write"
    /\ \E v \in removes[p]:
        /\ published' = published \ {v}
        /\ removes' = [removes EXCEPT ![p] = @ \ {v}]
    /\ UNCHANGED <<stored, rpc, ppc, seen, adds>>

Finish(p) ==
    /\ ~Exact
    /\ ppc[p] = "write"
    /\ adds[p] = {}
    /\ removes[p] = {}
    /\ ppc' = [ppc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<stored, published, rpc, seen, adds, removes>>

Next ==
    \/ \E r \in Routers: Store(r) \/ Check(r) \/ Done(r) \/ Die(r) \/ Expire(r)
    \/ \E p \in Planes: ReadPublished(p) \/ ReadStored(p) \/ SetExactly(p) \/ Add(p) \/ Remove(p) \/ Finish(p)

Fairness ==
    /\ \A r \in Routers: WF_vars(Store(r)) /\ WF_vars(Check(r)) /\ WF_vars(Done(r)) /\ WF_vars(Expire(r))
    /\ \A p \in Planes:
        WF_vars(ReadPublished(p)) /\ WF_vars(ReadStored(p)) /\ WF_vars(SetExactly(p)) /\ WF_vars(Add(p))
        /\ WF_vars(Remove(p)) /\ WF_vars(Finish(p))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ------------------------------ claims ----------------------------------- *)

\* While the authority may check a router's value, DNS answers it.
CheckedWhilePublished == \A r \in Routers: rpc[r] = "checking" => r \in published

\* Nothing is published that no router stored.
NothingInvented == published \subseteq {r \in Routers: rpc[r] # "idle"}

\* Every router that stays alive gets to the authority and is done.
EveryLiveRouterDone == \A r \in Routers: <>(rpc[r] \in {"done", "dead", "gone"})

\* Once every router is done or gone, the name ends up answering nothing, and stays so.
NothingLeftOver ==
    (\A r \in Routers: rpc[r] \in {"done", "gone"}) ~> [](published = {} /\ stored = {})

=============================================================================
