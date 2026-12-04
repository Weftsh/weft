------------------------------ MODULE AliasSwap ------------------------------
(***************************************************************************)
(* A project's production alias (crates/domain/src/alias.rs) under         *)
(* concurrent promotes, rollbacks and image garbage collection.            *)
(*                                                                         *)
(* Builds finish ready (with an image in the bucket) or failed. Several    *)
(* actors each read the alias, then apply a promote or a rollback with a   *)
(* compare-and-set on its version. The alias keeps up to Keep earlier      *)
(* revisions for rollback. A garbage collector reads which revisions the   *)
(* alias retains and deletes the images of the others.                     *)
(*                                                                         *)
(* Naive = TRUE: the collector deletes from the set it read earlier,       *)
(* instead of re-checking each image against the alias as it deletes      *)
(* (`ProductionAlias::retains` inside the same transaction).               *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Revisions,  \* builds of the project
    Actors,     \* people, agents or merges promoting and rolling back at once
    Keep,       \* earlier revisions kept for rollback
    Naive

VARIABLES
    status,     \* status[r]: "building", "ready", "failed" or "skipped" (decision 0068)
    image,      \* image[r]: the revision's image is in the bucket
    current,    \* the revision production serves, or None
    previous,   \* earlier revisions, oldest first, at most Keep of them
    version,    \* bumped by every change to the alias
    intent,     \* intent[a]: what actor a read and means to do
    gcSeen      \* the revisions the collector last read as retained, or {} when idle

vars == <<status, image, current, previous, version, intent, gcSeen>>

None == "none"
Idle == [op |-> "none", target |-> None, read |-> 0]
MaxVersion == 4

Range(s) == {s[i] : i \in 1..Len(s)}
Retained == (IF current = None THEN {} ELSE {current}) \cup Range(previous)
Last(s) == s[Len(s)]
Trim(s) == IF Len(s) > Keep THEN SubSeq(s, Len(s) - Keep + 1, Len(s)) ELSE s

Init ==
    /\ status = [r \in Revisions |-> "building"]
    /\ image = [r \in Revisions |-> FALSE]
    /\ current = None
    /\ previous = <<>>
    /\ version = 0
    /\ intent = [a \in Actors |-> Idle]
    /\ gcSeen = {}

Build(r) ==
    /\ status[r] = "building"
    /\ \/ status' = [status EXCEPT ![r] = "ready"] /\ image' = [image EXCEPT ![r] = TRUE]
       \/ \E ending \in {"failed", "skipped"} : status' = [status EXCEPT ![r] = ending] /\ UNCHANGED image
    /\ UNCHANGED <<current, previous, version, intent, gcSeen>>

ReadPromote(a, r) ==
    /\ intent[a] = Idle
    /\ version < MaxVersion
    /\ intent' = [intent EXCEPT ![a] = [op |-> "promote", target |-> r, read |-> version]]
    /\ UNCHANGED <<status, image, current, previous, version, gcSeen>>

ReadRollback(a) ==
    /\ intent[a] = Idle
    /\ version < MaxVersion
    /\ intent' = [intent EXCEPT ![a] = [op |-> "rollback", target |-> None, read |-> version]]
    /\ UNCHANGED <<status, image, current, previous, version, gcSeen>>

\* The compare-and-set: the alias is unchanged since it was read, and the target can take traffic.
Apply(a) ==
    LET i == intent[a] IN
    /\ i # Idle
    /\ intent' = [intent EXCEPT ![a] = Idle]
    /\ IF i.read = version /\ i.op = "promote" /\ status[i.target] = "ready" /\ image[i.target]
            /\ i.target # current
       THEN /\ current' = i.target
            /\ previous' = IF current = None THEN previous ELSE Trim(Append(previous, current))
            /\ version' = version + 1
       ELSE IF i.read = version /\ i.op = "rollback" /\ previous # <<>>
       THEN /\ current' = Last(previous)
            /\ previous' = SubSeq(previous, 1, Len(previous) - 1)
            /\ version' = version + 1
       ELSE UNCHANGED <<current, previous, version>>
    /\ UNCHANGED <<status, image, gcSeen>>

GcRead ==
    /\ gcSeen = {}
    /\ gcSeen' = Retained \cup {None}
    /\ UNCHANGED <<status, image, current, previous, version, intent>>

\* Delete one ready revision's image that is not retained: as read earlier (naive), or as the alias is now.
GcDelete(r) ==
    /\ gcSeen # {}
    /\ status[r] = "ready"
    /\ image[r]
    /\ r \notin (IF Naive THEN gcSeen ELSE Retained)
    /\ image' = [image EXCEPT ![r] = FALSE]
    /\ UNCHANGED <<status, current, previous, version, intent, gcSeen>>

GcDone ==
    /\ gcSeen # {}
    /\ gcSeen' = {}
    /\ UNCHANGED <<status, image, current, previous, version, intent>>

Next ==
    \/ \E r \in Revisions : Build(r) \/ GcDelete(r)
    \/ \E a \in Actors : ReadRollback(a) \/ Apply(a) \/ \E r \in Revisions : ReadPromote(a, r)
    \/ GcRead \/ GcDone

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ status \in [Revisions -> {"building", "ready", "failed", "skipped"}]
    /\ image \in [Revisions -> BOOLEAN]
    /\ current \in Revisions \cup {None}
    /\ Len(previous) <= Keep
    /\ version \in 0..MaxVersion

\* Production always points at a ready revision whose image exists.
ProductionIsReady == current # None => status[current] = "ready" /\ image[current]

\* Rollback to the previous revision is always possible: every revision kept for it still has its image.
RollbackAlwaysPossible == \A i \in 1..Len(previous) : image[previous[i]]

\* Once production points somewhere, it never points nowhere again.
NeverDark == [][current # None => current' # None]_vars
=============================================================================
