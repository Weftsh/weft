-------------------------------- MODULE Names --------------------------------
(***************************************************************************)
(* Weft's names in DNS (decision 0050, crates/application/src/names.rs):   *)
(* every control plane reconciles the published zone to the one derived    *)
(* from where apps run, as a loop, with no lock between them.              *)
(*                                                                         *)
(* A pass reads what is published, then where apps run, and writes each    *)
(* name that differs, one at a time. Meanwhile apps are deployed, moved    *)
(* and removed (`wanted` changes), other control planes run their own      *)
(* passes, and a write can fail or succeed with its answer lost, which     *)
(* ends the pass. Someone else's records share the zone (`Theirs`).        *)
(*                                                                         *)
(* A pass can write what it read as wanted after the store has moved on,  *)
(* or after another plane wrote something newer: a stale write. What is    *)
(* claimed is that no write is ever invented or touches another's record,  *)
(* and that once apps stop moving every name ends up pointing where its    *)
(* app runs, and stays there.                                              *)
(*                                                                         *)
(* Cached = TRUE: a plane trusts its own record of what it wrote instead   *)
(* of reading what is published each pass; a lost answer leaves a record   *)
(* nobody corrects. Unscoped = TRUE: a pass removes every published name   *)
(* it does not want, the zone owner's included (`OurDomains::holds`).      *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Ours,         \* the names Weft gives out
    Theirs,       \* names someone else keeps in the same zone
    Values,       \* what a name can point at; {} is no record
    Planes,       \* control planes, each running the loop
    MaxChanges,   \* deploys, moves and removals of apps
    MaxFailures,  \* writes that fail, or whose answer is lost
    Cached,
    Unscoped

VARIABLES
    wanted,     \* wanted[n]: where the app named n runs, by the store
    published,  \* published[n]: what DNS answers for n
    pc,         \* pc[p]: "idle", "read" (has read what is published) or "write"
    seen,       \* seen[p][n]: what p read as published, during "read"
    todo,       \* todo[p][n]: what p will write for n, during "write"; Skip for a name it leaves alone
    record,     \* record[p][n]: what p last wrote for n, as it knows (Cached)
    ever,       \* ever[n]: everything n was ever wanted at, and {} (history)
    changes,
    failures

vars == <<wanted, published, pc, seen, todo, record, ever, changes, failures>>

Names == Ours \cup Theirs
TheirValue == CHOOSE v \in Values : v # {}
\* What `todo` holds for a name a pass leaves alone: a set, so that TLC can compare it with the values.
Skip == {"skip"}
NoWrite == [n \in Names |-> Skip]

Init ==
    /\ wanted \in [Names -> Values]
    /\ \A t \in Theirs: wanted[t] = {}
    /\ published = [n \in Names |-> IF n \in Theirs THEN TheirValue ELSE {}]
    /\ pc = [p \in Planes |-> "idle"]
    /\ seen = [p \in Planes |-> [n \in Names |-> {}]]
    /\ todo = [p \in Planes |-> NoWrite]
    /\ record = [p \in Planes |-> [n \in Names |-> {}]]
    /\ ever = [n \in Names |-> {wanted[n], {}}]
    /\ changes = 0
    /\ failures = 0

\* An app deployed, moved or removed.
Change(n, v) ==
    /\ changes < MaxChanges
    /\ n \in Ours
    /\ wanted[n] # v
    /\ wanted' = [wanted EXCEPT ![n] = v]
    /\ ever' = [ever EXCEPT ![n] = @ \cup {v}]
    /\ changes' = changes + 1
    /\ UNCHANGED <<published, pc, seen, todo, record, failures>>

ReadPublished(p) ==
    /\ pc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = IF Cached THEN record[p] ELSE published]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<wanted, published, todo, record, ever, changes, failures>>

\* Where apps run, read after what is published; what differs is what the pass will write.
ReadWanted(p) ==
    LET mine(n) == Unscoped \/ n \in Ours
        differs(n) == mine(n) /\ seen[p][n] # wanted[n]
    IN
    /\ pc[p] = "read"
    /\ todo' = [todo EXCEPT ![p] = [n \in Names |-> IF differs(n) THEN wanted[n] ELSE Skip]]
    /\ pc' = [pc EXCEPT ![p] = IF \E n \in Names: differs(n) THEN "write" ELSE "idle"]
    /\ UNCHANGED <<wanted, published, seen, record, ever, changes, failures>>

Pending(p) == {n \in Names : todo[p][n] # Skip}

Finish(p, n) ==
    /\ todo' = [todo EXCEPT ![p][n] = Skip]
    /\ pc' = [pc EXCEPT ![p] = IF Pending(p) = {n} THEN "idle" ELSE "write"]

Write(p, n) ==
    /\ pc[p] = "write"
    /\ n \in Pending(p)
    /\ published' = [published EXCEPT ![n] = todo[p][n]]
    /\ record' = [record EXCEPT ![p][n] = todo[p][n]]
    /\ Finish(p, n)
    /\ UNCHANGED <<wanted, seen, ever, changes, failures>>

\* The provider refused or was unreachable: nothing changed, and the pass ends.
WriteFails(p, n) ==
    /\ pc[p] = "write"
    /\ n \in Pending(p)
    /\ failures < MaxFailures
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ todo' = [todo EXCEPT ![p] = NoWrite]
    /\ failures' = failures + 1
    /\ UNCHANGED <<wanted, published, seen, record, ever, changes>>

\* The provider made the change but its answer never came: the pass ends without knowing.
AnswerLost(p, n) ==
    /\ pc[p] = "write"
    /\ n \in Pending(p)
    /\ failures < MaxFailures
    /\ published' = [published EXCEPT ![n] = todo[p][n]]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ todo' = [todo EXCEPT ![p] = NoWrite]
    /\ failures' = failures + 1
    /\ UNCHANGED <<wanted, seen, record, ever, changes>>

Next ==
    \/ \E n \in Names, v \in Values: Change(n, v)
    \/ \E p \in Planes:
        \/ ReadPublished(p)
        \/ ReadWanted(p)
        \/ \E n \in Names: Write(p, n) \/ WriteFails(p, n) \/ AnswerLost(p, n)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes:
        /\ WF_vars(ReadPublished(p))
        /\ WF_vars(ReadWanted(p))
        /\ \A n \in Names: WF_vars(Write(p, n))

TypeOK ==
    /\ wanted \in [Names -> Values]
    /\ published \in [Names -> Values]
    /\ pc \in [Planes -> {"idle", "read", "write"}]
    /\ changes <= MaxChanges /\ failures <= MaxFailures

\* Every name points at somewhere its app ran, or nowhere: nothing is invented.
NeverInvented == \A n \in Ours: published[n] \in ever[n]

\* The zone owner's own records are never touched.
TheirsUntouched == \A t \in Theirs: published[t] = TheirValue

\* Once apps stop moving, every name ends up pointing where its app runs, and stays there.
Converges == <>[](\A n \in Ours: published[n] = wanted[n])

=============================================================================
