----------------------------- MODULE CloudLimit -----------------------------
(***************************************************************************)
(* An account's server limit changed while servers are reserved under it   *)
(* (decision 0073; CloudStore::reserve and set_limit, crates/application/  *)
(* src/clouds.rs).                                                         *)
(*                                                                         *)
(* Control planes, for the autoscaler or for a person's `weft servers      *)
(* create`, read the account and then reserve a server under its limit;    *)
(* servers are removed; a person sets the limit (`weft clouds limit`, or   *)
(* connecting the account again) at any moment. A limit is never set below *)
(* the servers kept, and the store does each reservation and each change   *)
(* of the limit as one step under one lock.                                *)
(*                                                                         *)
(* Mode "correct": a reservation counts against the limit the store holds  *)
(* as it reserves, and a change refuses a limit below the servers kept.    *)
(* "stale": a reservation counts against the limit its plane read with the *)
(* account, before. "unchecked": the limit may be set below what is kept.  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Ids,        \* servers that may be reserved, each once
    Limits,     \* the limits a person may set
    Start,      \* the limit the account was connected with
    Mode

VARIABLES
    limit,      \* the account's limit, as the store holds it
    kept,       \* the servers reserved or made under it
    used,       \* every server reserved so far (ids are never reused)
    seen,       \* seen[p]: the limit plane p read with the account, 0 before it reads
    pc          \* pc[p]: "idle", or "read" once it has read the account

vars == <<limit, kept, used, seen, pc>>

Init ==
    /\ limit = Start
    /\ kept = {}
    /\ used = {}
    /\ seen = [p \in Planes |-> 0]
    /\ pc = [p \in Planes |-> "idle"]

\* A plane reads the account, its limit with it, before it reserves.
Read(p) ==
    /\ pc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = limit]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<limit, kept, used>>

\* The store's compare-and-set: one step under the lock.
Reserve(p, s) ==
    /\ pc[p] = "read"
    /\ s \notin used
    /\ Cardinality(kept) < (IF Mode = "stale" THEN seen[p] ELSE limit)
    /\ kept' = kept \cup {s}
    /\ used' = used \cup {s}
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<limit, seen>>

\* The limit stood in the way, or the plane gave up: it reserves nothing this time.
GiveUp(p) ==
    /\ pc[p] = "read"
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<limit, kept, used, seen>>

Remove(s) ==
    /\ s \in kept
    /\ kept' = kept \ {s}
    /\ UNCHANGED <<limit, used, seen, pc>>

\* A person sets the limit: one step under the same lock, refused below what is kept.
SetLimit(n) ==
    /\ n \in Limits
    /\ Mode = "unchecked" \/ Cardinality(kept) <= n
    /\ limit' = n
    /\ UNCHANGED <<kept, used, seen, pc>>

Next ==
    \/ \E p \in Planes : Read(p) \/ GiveUp(p) \/ \E s \in Ids : Reserve(p, s)
    \/ \E s \in Ids : Remove(s)
    \/ \E n \in Limits : SetLimit(n)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ limit \in Limits \cup {Start}
    /\ kept \subseteq Ids /\ used \subseteq Ids /\ kept \subseteq used
    /\ seen \in [Planes -> {0} \cup Limits \cup {Start}]
    /\ pc \in [Planes -> {"idle", "read"}]

\* No team pays for more servers than the limit it set last.
NeverOverLimit == Cardinality(kept) <= limit
=============================================================================
