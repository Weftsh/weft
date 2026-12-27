---------------------------- MODULE DiskReports ----------------------------
(***************************************************************************)
(* One server's report of what its apps wrote to disk, sent twice at once  *)
(* (decision 0082; crates/adapters/postgres/src/disk_writes.rs): an agent  *)
(* that had no answer in time sends again while the first is still kept.   *)
(*                                                                         *)
(* A report names many rows, one for each app, and is kept in one          *)
(* transaction of two statements. The first holds the rows it names that   *)
(* were there as it began, and takes back those measured with nothing      *)
(* written. The second writes the others, new or not. A row is held until  *)
(* the transaction ends, and one that wants it waits.                      *)
(*                                                                         *)
(* Mode "ordered": both statements go through the rows in one order.       *)
(* "as-named": in the order the report has them, and the second report has *)
(* them the other way round. "only-gone": in one order, but the first      *)
(* statement holds only the rows it takes back.                            *)
(*                                                                         *)
(* Left out: two servers, which share no row, since the server is part of  *)
(* the key; a transaction that fails, which leaves nothing; a third report *)
(* at the same moment, and a project's deletion. Postgres ends one of two  *)
(* that wait for each other, and the agent sends that report again.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS Rows, Mode

ASSUME Rows \subseteq Nat /\ Mode \in {"ordered", "as-named", "only-gone"}

VARIABLES
    there,   \* the rows that were there before either report
    says,    \* says[r][x]: whether report r has x "gone" or "kept"
    row,     \* what is committed of each row: the report that wrote it, Before or None
    pc,      \* where each report is: "idle", "holds", "writes" or "done"
    left,    \* the rows its statement has yet to come to
    holder,  \* the report that holds each row, or None
    last     \* the report that was committed last, or None

vars == <<there, says, row, pc, left, holder, last>>

Reports == {1, 2}
None == 0
Before == 3 \* what was said of a row before either report

Init ==
    /\ there \in SUBSET Rows
    /\ says \in [Reports -> [Rows -> {"gone", "kept"}]]
    /\ row = [x \in Rows |-> IF x \in there THEN Before ELSE None]
    /\ pc = [r \in Reports |-> "idle"]
    /\ left = [r \in Reports |-> {}]
    /\ holder = [x \in Rows |-> None]
    /\ last = None

\* The row the statement of `r` comes to next.
NextRow(r) ==
    CHOOSE x \in left[r] : \A y \in left[r] \ {x} : IF Mode = "as-named" /\ r = 2 THEN x > y ELSE x < y

Free(r, x) == holder[x] \in {None, r}

\* The first statement sees the rows that are committed as it begins.
Begins(r) ==
    /\ pc[r] = "idle" /\ pc' = [pc EXCEPT ![r] = "holds"]
    /\ left' = [left EXCEPT ![r] =
                   {x \in Rows : row[x] # None /\ (Mode = "only-gone" => says[r][x] = "gone")}]
    /\ UNCHANGED <<there, says, row, holder, last>>

\* It comes to a row, having waited for it: one taken back meanwhile is passed by.
Holds(r) ==
    /\ pc[r] = "holds" /\ left[r] # {}
    /\ LET x == NextRow(r) IN
        /\ Free(r, x)
        /\ holder' = IF row[x] = None THEN holder ELSE [holder EXCEPT ![x] = r]
        /\ left' = [left EXCEPT ![r] = @ \ {x}]
    /\ UNCHANGED <<there, says, row, pc, last>>

GoesOn(r) ==
    /\ pc[r] = "holds" /\ left[r] = {} /\ pc' = [pc EXCEPT ![r] = "writes"]
    /\ left' = [left EXCEPT ![r] = {x \in Rows : says[r][x] = "kept"}]
    /\ UNCHANGED <<there, says, row, holder, last>>

\* The second statement writes a row, and from then on holds it: a new one too, by its key.
Writes(r) ==
    /\ pc[r] = "writes" /\ left[r] # {}
    /\ LET x == NextRow(r) IN
        /\ Free(r, x)
        /\ holder' = [holder EXCEPT ![x] = r]
        /\ left' = [left EXCEPT ![r] = @ \ {x}]
    /\ UNCHANGED <<there, says, row, pc, last>>

Commits(r) ==
    /\ pc[r] = "writes" /\ left[r] = {} /\ pc' = [pc EXCEPT ![r] = "done"]
    /\ row' = [x \in Rows |->
                  IF holder[x] # r THEN row[x] ELSE IF says[r][x] = "kept" THEN r ELSE None]
    /\ holder' = [x \in Rows |-> IF holder[x] = r THEN None ELSE holder[x]]
    /\ last' = r
    /\ UNCHANGED <<there, says, left>>

Steps(r) == Begins(r) \/ Holds(r) \/ GoesOn(r) \/ Writes(r) \/ Commits(r)

Next == \E r \in Reports : Steps(r)

Spec == Init /\ [][Next]_vars /\ \A r \in Reports : WF_vars(Steps(r))

(* -------------------------------- claims --------------------------------- *)

TypeOK ==
    /\ there \subseteq Rows /\ last \in {None} \cup Reports
    /\ \A x \in Rows : holder[x] \in {None} \cup Reports /\ row[x] \in {None, Before} \cup Reports
    /\ \A r \in Reports : pc[r] \in {"idle", "holds", "writes", "done"} /\ left[r] \subseteq Rows

\* Neither waits for a row the other holds while the other waits for one of its own.
Waits(r) == pc[r] \in {"holds", "writes"} /\ left[r] # {} /\ ~Free(r, NextRow(r))
NeverBothWait == ~(Waits(1) /\ Waits(2))

\* Once both are kept, each row is as the one committed last says. A row that is new, and of which the two say different
\* things, may stay though the last took it back: its first statement began before the row was there. The next full
\* report takes it back.
Whole ==
    (\A r \in Reports : pc[r] = "done") =>
        \A x \in Rows :
            (x \in there \/ says[1][x] = says[2][x]) => (row[x] = None) = (says[last][x] = "gone")

LastWrites ==
    (\A r \in Reports : pc[r] = "done") => \A x \in Rows : says[last][x] = "kept" => row[x] = last

EveryReportIsKept == \A r \in Reports : <>(pc[r] = "done")
=============================================================================
