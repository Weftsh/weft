---------------------------- MODULE MinuteReports ----------------------------
(***************************************************************************)
(* The minutes servers send of their apps, kept by one transaction for     *)
(* each report (decision 0054; `record_projects` in                        *)
(* crates/adapters/postgres/src/metrics.rs).                               *)
(*                                                                         *)
(* A report writes its own rows, then deletes those of its projects that   *)
(* are too old, whichever server wrote them. It locks each row as it comes *)
(* to it and lets go of all of them as it ends. It may stop at any step,   *)
(* and its server then sends it again. One server's report may be there    *)
(* twice at once, and the control planes' clocks may differ, so a row one  *)
(* report writes again may be too old for another.                         *)
(*                                                                         *)
(* A row is a number: the rows' numbers are the order of their keys.       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Reports,
    Writes,     \* the rows each report writes
    TooOld,     \* the rows each report finds too old
    Before,     \* the rows there before any report
    Falling,    \* the reports whose server names its projects the other way round
    Sorts,      \* a report writes in the order of the keys, however its server named them
    PassesBy,   \* a row another report holds is left to it, not waited for, when deleting
    MaxStops

VARIABLES
    at,         \* what each report is doing: "writes", "deletes", "kept"
    left,       \* the rows its statement has yet to come to
    holds,      \* the rows it has locked
    table,      \* the rows there for everybody
    stops

vars == <<at, left, holds, table, stops>>

Rows == Before \cup UNION {Writes[r] : r \in Reports}

TypeOK ==
    /\ at \in [Reports -> {"writes", "deletes", "kept"}]
    /\ left \in [Reports -> SUBSET Rows]
    /\ holds \in [Reports -> SUBSET Rows]
    /\ table \subseteq Rows
    /\ stops \in 0..MaxStops

Init ==
    /\ at = [r \in Reports |-> "writes"]
    /\ left = Writes
    /\ holds = [r \in Reports |-> {}]
    /\ table = Before
    /\ stops = 0

\* The row the report's statement comes to next. A DELETE finds its rows in an order of the database's own choosing,
\* here that of its report.
NextRow(r) ==
    LET falls == r \in Falling /\ (at[r] = "deletes" \/ ~Sorts)
    IN CHOOSE x \in left[r] : \A y \in left[r] : IF falls THEN x >= y ELSE x <= y

HeldByAnother(r, x) == \E q \in Reports \ {r} : x \in holds[q]

Write(r) ==
    /\ at[r] = "writes" /\ left[r] # {}
    /\ LET x == NextRow(r) IN
        /\ ~HeldByAnother(r, x)
        /\ holds' = [holds EXCEPT ![r] = @ \cup {x}]
        /\ left' = [left EXCEPT ![r] = @ \ {x}]
    /\ UNCHANGED <<at, table, stops>>

\* It sees what is there for everybody as the statement begins.
StartDeleting(r) ==
    /\ at[r] = "writes" /\ left[r] = {}
    /\ at' = [at EXCEPT ![r] = "deletes"]
    /\ left' = [left EXCEPT ![r] = TooOld[r] \cap table]
    /\ UNCHANGED <<holds, table, stops>>

Delete(r) ==
    /\ at[r] = "deletes" /\ left[r] # {}
    /\ LET x == NextRow(r) IN
        /\ HeldByAnother(r, x) => PassesBy
        /\ holds' = IF HeldByAnother(r, x) \/ x \notin table THEN holds ELSE [holds EXCEPT ![r] = @ \cup {x}]
        /\ left' = [left EXCEPT ![r] = @ \ {x}]
    /\ UNCHANGED <<at, table, stops>>

Commit(r) ==
    /\ at[r] = "deletes" /\ left[r] = {}
    /\ at' = [at EXCEPT ![r] = "kept"]
    /\ table' = (table \cup Writes[r]) \ (holds[r] \cap TooOld[r])
    /\ holds' = [holds EXCEPT ![r] = {}]
    /\ UNCHANGED <<left, stops>>

\* Its control plane or its connection goes: nothing of it stays, and its server sends it again.
Stop(r) ==
    /\ at[r] # "kept" /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ at' = [at EXCEPT ![r] = "writes"]
    /\ left' = [left EXCEPT ![r] = Writes[r]]
    /\ holds' = [holds EXCEPT ![r] = {}]
    /\ UNCHANGED table

Step(r) == Write(r) \/ StartDeleting(r) \/ Delete(r) \/ Commit(r)

AllKept == \A r \in Reports : at[r] = "kept"

Next == (\E r \in Reports : Step(r) \/ Stop(r)) \/ (AllKept /\ UNCHANGED vars)

Spec == Init /\ [][Next]_vars /\ \A r \in Reports : WF_vars(Step(r))

WaitsFor(r, q) ==
    /\ q # r /\ left[r] # {}
    /\ NextRow(r) \in holds[q]
    /\ at[r] = "writes" \/ ~PassesBy

(* No reports wait for each other in a ring: Postgres ends one of such with "deadlock detected". *)
NoneInARing ==
    \A ring \in SUBSET Reports \ {{}} : \E r \in ring : \A q \in ring : ~WaitsFor(r, q)

(* What a report wrote is there once it was kept, but for what another found too old. *)
KeptWhole ==
    \A r \in Reports : at[r] = "kept" => Writes[r] \ UNION {TooOld[q] : q \in Reports} \subseteq table

(* A report takes nothing but what is too old for one of them. *)
NoOtherGoes == Before \ UNION {TooOld[q] : q \in Reports} \subseteq table

EachIsKept == <>AllKept

(* What was passed by was left to a report that deletes it. *)
OldGoesInTheEnd ==
    <>[](\A x \in Before : (\E r \in Reports : x \in TooOld[r]) => x \notin table \/ \E r \in Reports : x \in Writes[r])
=============================================================================
