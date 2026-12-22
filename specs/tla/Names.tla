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
(* Where a provider keeps no owner beside a record (DigitalOcean), a name  *)
(* is Weft's by a mark, a record of its own: a change is then more than    *)
(* one write, and can be cut off between two (`WriteCut`). The mark is the *)
(* first made and the last removed, so a cut leaves a mark with nothing    *)
(* beside it, which a pass reads and finishes.                             *)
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
(* AddressFirst = TRUE: the mark is made after the addresses and removed   *)
(* before them, so a cut leaves an address nobody knows for Weft's: never  *)
(* moved, never taken down.                                                *)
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
    Unscoped,
    AddressFirst

VARIABLES
    wanted,     \* wanted[n]: where the app named n runs, by the store
    published,  \* published[n]: what DNS answers for n
    marked,     \* marked[n]: whether Weft's mark is at n
    pc,         \* pc[p]: "idle", "read" (has read what is published) or "write"
    seen,       \* seen[p][n]: what p read as published, during "read"
    todo,       \* todo[p][n]: what p will write for n, during "write"; Skip for a name it leaves alone
    record,     \* record[p][n]: what p last wrote for n, as it knows (Cached)
    ever,       \* ever[n]: everything n was ever wanted at, and {} (history)
    changes,
    failures

vars == <<wanted, published, marked, pc, seen, todo, record, ever, changes, failures>>

Names == Ours \cup Theirs
TheirValue == CHOOSE v \in Values : v # {}
\* What `todo` holds for a name a pass leaves alone: a set, so that TLC can compare it with the values.
Skip == {"skip"}
\* What a pass reads at a name with Weft's mark and no address: something to finish or to remove.
Half == {"half"}
NoWrite == [n \in Names |-> Skip]

Init ==
    /\ wanted \in [Names -> Values]
    /\ \A t \in Theirs: wanted[t] = {}
    /\ published = [n \in Names |-> IF n \in Theirs THEN TheirValue ELSE {}]
    /\ marked = [n \in Names |-> FALSE]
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
    /\ UNCHANGED <<published, marked, pc, seen, todo, record, failures>>

\* What a listing says is at n: an address with no mark is taken for the zone owner's.
Listed(n) ==
    CASE n \in Theirs -> published[n]
      [] ~marked[n] -> {}
      [] published[n] = {} -> Half
      [] OTHER -> published[n]

ReadPublished(p) ==
    /\ pc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = IF Cached THEN record[p] ELSE [n \in Names |-> Listed(n)]]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<wanted, published, marked, todo, record, ever, changes, failures>>

\* Where apps run, read after what is published; what differs is what the pass will write.
ReadWanted(p) ==
    LET mine(n) == Unscoped \/ n \in Ours
        differs(n) == mine(n) /\ seen[p][n] # wanted[n]
    IN
    /\ pc[p] = "read"
    /\ todo' = [todo EXCEPT ![p] = [n \in Names |-> IF differs(n) THEN wanted[n] ELSE Skip]]
    /\ pc' = [pc EXCEPT ![p] = IF \E n \in Names: differs(n) THEN "write" ELSE "idle"]
    /\ UNCHANGED <<wanted, published, marked, seen, record, ever, changes, failures>>

Pending(p) == {n \in Names : todo[p][n] # Skip}

Finish(p, n) ==
    /\ todo' = [todo EXCEPT ![p][n] = Skip]
    /\ pc' = [pc EXCEPT ![p] = IF Pending(p) = {n} THEN "idle" ELSE "write"]

\* An address of ours with no mark is refused as its owner's, and stays as it is.
Refused(n) == n \in Ours /\ published[n] # {} /\ ~marked[n]

Sent(p, n) ==
    /\ published' = [published EXCEPT ![n] = IF Refused(n) THEN @ ELSE todo[p][n]]
    /\ marked' = [marked EXCEPT ![n] = IF Refused(n) THEN @ ELSE todo[p][n] # {}]

Write(p, n) ==
    /\ pc[p] = "write"
    /\ n \in Pending(p)
    /\ Sent(p, n)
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
    /\ UNCHANGED <<wanted, published, marked, seen, record, ever, changes>>

\* Cut off between two writes, the process ended or the provider gone: a name being made or removed has its mark and
\* no address (or, AddressFirst, its address and no mark). A name moved keeps its mark throughout.
WriteCut(p, n) ==
    LET made == published[n] = {} /\ todo[p][n] # {} /\ ~marked[n]
        removed == published[n] # {} /\ todo[p][n] = {} /\ marked[n]
    IN
    /\ pc[p] = "write"
    /\ n \in Pending(p) \cap Ours
    /\ failures < MaxFailures
    /\ made \/ removed
    /\ published' = IF made = AddressFirst
                      THEN [published EXCEPT ![n] = IF made THEN todo[p][n] ELSE {}]
                      ELSE published
    /\ marked' = [marked EXCEPT ![n] = ~AddressFirst]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ todo' = [todo EXCEPT ![p] = NoWrite]
    /\ failures' = failures + 1
    /\ UNCHANGED <<wanted, seen, record, ever, changes>>

\* The provider made the change but its answer never came: the pass ends without knowing.
AnswerLost(p, n) ==
    /\ pc[p] = "write"
    /\ n \in Pending(p)
    /\ failures < MaxFailures
    /\ Sent(p, n)
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ todo' = [todo EXCEPT ![p] = NoWrite]
    /\ failures' = failures + 1
    /\ UNCHANGED <<wanted, seen, record, ever, changes>>

Next ==
    \/ \E n \in Names, v \in Values: Change(n, v)
    \/ \E p \in Planes:
        \/ ReadPublished(p)
        \/ ReadWanted(p)
        \/ \E n \in Names: Write(p, n) \/ WriteFails(p, n) \/ WriteCut(p, n) \/ AnswerLost(p, n)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes:
        /\ WF_vars(ReadPublished(p))
        /\ WF_vars(ReadWanted(p))
        /\ \A n \in Names: WF_vars(Write(p, n))

TypeOK ==
    /\ wanted \in [Names -> Values]
    /\ published \in [Names -> Values]
    /\ marked \in [Names -> BOOLEAN]
    /\ pc \in [Planes -> {"idle", "read", "write"}]
    /\ changes <= MaxChanges /\ failures <= MaxFailures

\* Every name points at somewhere its app ran, or nowhere: nothing is invented.
NeverInvented == \A n \in Ours: published[n] \in ever[n]

\* The zone owner's own records are never touched.
TheirsUntouched == \A t \in Theirs: published[t] = TheirValue

\* Once apps stop moving, every name ends up pointing where its app runs, and stays there.
\* Its mark is there just when it does, so nothing is left behind that a later pass would not know for Weft's.
Converges == <>[](\A n \in Ours: published[n] = wanted[n] /\ (marked[n] <=> wanted[n] # {}))

=============================================================================
