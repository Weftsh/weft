---------------------------- MODULE ServiceOps ----------------------------
(***************************************************************************)
(* Backups and restores of one marketplace service (decision 0214). The    *)
(* control plane begins one when the table below lets it, under the        *)
(* service's row, giving it a number of its own and an end. The service's  *)
(* server reads what it is asked to run, runs it, and says how it ended;   *)
(* the word may be late, or never come, as the server may die at any point.*)
(* Work past its end is over: a backup has failed and the service is as it *)
(* was, a restore has left it failed, and only a restore that ends brings  *)
(* it back.                                                                *)
(*                                                                         *)
(* A server stops what it runs by the end it was told. That is a condition *)
(* on the runtime that is to run these, which does not exist yet: see      *)
(* `Outlives`.                                                             *)
(*                                                                         *)
(* Each flag is a naive version the checks must catch:                     *)
(*   Unruled   a backup or a restore begins wherever the service stands    *)
(*   Unnamed   a server's word that work ended does not say which          *)
(*   Endless   work has no end but the server's word                       *)
(*   Outlives  a server goes on with work past its end                     *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS MaxWorks, Unruled, Unnamed, Endless, Outlives

\* Where a service stands, and every step between: equal to `crates/domain/src/marketplace/status.rs`'s table (a
\* conformance test).
Statuses == {"provisioning", "running", "backing_up", "restoring", "failed", "stopped"}

\* BEGIN TRANSITIONS
Transitions == {
    <<"provisioning", "started", "running">>,
    <<"provisioning", "failed", "failed">>,
    <<"running", "stopped", "stopped">>,
    <<"stopped", "started", "running">>,
    <<"running", "backup_began", "backing_up">>,
    <<"backing_up", "backup_ended", "running">>,
    <<"running", "restore_began", "restoring">>,
    <<"failed", "restore_began", "restoring">>,
    <<"restoring", "restore_ended", "running">>,
    <<"restoring", "restore_failed", "failed">>
}
\* END TRANSITIONS

Kinds == {"backup", "restore"}
Works == 1..MaxWorks

VARIABLES
    status,   \* where the control plane has the service
    work,     \* the number of the work in hand, 0 when there is none
    kind,     \* kind[w]: what work w is, "none" before it began
    begun,    \* how many works have begun
    running,  \* the works the server is running now
    taken,    \* the works the server has started, which it starts once
    said,     \* what the server said of each work it ended and has not been heard on: <<number, whether it did it>>
    half,     \* the database is part what it was and part what is being restored
    records   \* records[w]: the record of the backup work w makes

vars == <<status, work, kind, begun, running, taken, said, half, records>>

Has(from, on) == \E t \in Transitions : t[1] = from /\ t[2] = on
After(from, on) == (CHOOSE t \in Transitions : t[1] = from /\ t[2] = on)[3]

Init ==
    /\ status = "provisioning"
    /\ work = 0
    /\ kind = [w \in Works |-> "none"]
    /\ begun = 0
    /\ running = {}
    /\ taken = {}
    /\ said = {}
    /\ half = FALSE
    /\ records = [w \in Works |-> "none"]

\* What a server says of the service itself, its work aside.
Turns(on) ==
    /\ Has(status, on)
    /\ status' = After(status, on)
    /\ UNCHANGED <<work, kind, begun, running, taken, said, half, records>>

Began(k) == IF k = "backup" THEN "backup_began" ELSE "restore_began"
During(k) == IF k = "backup" THEN "backing_up" ELSE "restoring"

\* A person, or the backup schedule, asks for one.
Begin(k) ==
    /\ begun < MaxWorks
    /\ Unruled \/ Has(status, Began(k))
    /\ status \notin {"provisioning", "stopped"}
    /\ status' = During(k)
    /\ begun' = begun + 1
    /\ work' = begun + 1
    /\ kind' = [kind EXCEPT ![begun + 1] = k]
    /\ records' = [records EXCEPT ![begun + 1] = IF k = "backup" THEN "pending" ELSE "none"]
    /\ UNCHANGED <<running, taken, said, half>>

\* The server reads what it is asked to run, and starts it. A restore replaces the database as it goes.
Take(w) ==
    /\ w = work
    /\ w \notin taken
    /\ taken' = taken \cup {w}
    /\ running' = running \cup {w}
    /\ half' = (half \/ kind[w] = "restore")
    /\ UNCHANGED <<status, work, kind, begun, said, records>>

\* It ends, done or not, and the server says so.
End(w, did) ==
    /\ w \in running
    /\ running' = running \ {w}
    /\ said' = said \cup {<<w, did>>}
    /\ half' = IF kind[w] = "restore" /\ did THEN FALSE ELSE half
    /\ UNCHANGED <<status, work, kind, begun, taken, records>>

\* The server dies, and starts again with none of what it was running, which it says nothing of.
Die ==
    /\ running # {}
    /\ running' = {}
    /\ UNCHANGED <<status, work, kind, begun, taken, said, half, records>>

EndOf(k, did) == IF k = "backup" THEN "backup_ended" ELSE IF did THEN "restore_ended" ELSE "restore_failed"

Record(w, did) ==
    IF kind[w] = "backup" THEN [records EXCEPT ![w] = IF did THEN "complete" ELSE "failed"] ELSE records

\* The control plane hears what the server said. Of anything but the work in hand, it is late and changes nothing.
Hear(w, did) ==
    /\ <<w, did>> \in said
    /\ said' = said \ {<<w, did>>}
    /\ IF w = work
       THEN /\ status' = After(status, EndOf(kind[w], did))
            /\ work' = 0
            /\ records' = Record(w, did)
       ELSE IF Unnamed /\ did
       THEN /\ status' = "running"
            /\ work' = 0
            /\ records' = Record(w, did)
       ELSE UNCHANGED <<status, work, records>>
    /\ UNCHANGED <<kind, begun, running, taken, half>>

\* The work in hand passes its end. The server, told when that is, has stopped it.
Lapse ==
    /\ ~Endless
    /\ work # 0
    /\ status' = After(status, EndOf(kind[work], FALSE))
    /\ records' = Record(work, FALSE)
    /\ work' = 0
    /\ running' = IF Outlives THEN running ELSE running \ {work}
    /\ UNCHANGED <<kind, begun, taken, said, half>>

Next ==
    \/ \E on \in {"started", "failed", "stopped"} : Turns(on)
    \/ \E k \in Kinds : Begin(k)
    \/ \E w \in Works : Take(w)
    \/ \E w \in Works, did \in BOOLEAN : End(w, did) \/ Hear(w, did)
    \/ Die
    \/ Lapse

Spec == Init /\ [][Next]_vars /\ WF_vars(Lapse)

TypeOK ==
    /\ status \in Statuses
    /\ work \in 0..MaxWorks
    /\ kind \in [Works -> Kinds \cup {"none"}]
    /\ begun \in 0..MaxWorks
    /\ running \subseteq Works
    /\ taken \subseteq Works
    /\ said \subseteq (Works \X BOOLEAN)
    /\ half \in BOOLEAN
    /\ records \in [Works -> {"none", "pending", "complete", "failed"}]

\* One at a time: a backup never reads the database a restore is writing, and no two restores write it at once.
OneAtATime == Cardinality(running) <= 1
NoneReadsHalf == half => \A w \in running : kind[w] # "backup"

\* A service said to be running, or being backed up, holds a whole database.
RunningIsWhole == status \in {"running", "backing_up", "stopped"} => ~half

\* A backup's record stands as pending only while it is the work in hand.
PendingIsInHand == \A w \in Works : records[w] = "pending" => w = work

\* Every step the control plane takes is one of the table's.
StepsInTable ==
    [][status' # status => \E t \in Transitions : t[1] = status /\ t[3] = status']_vars

\* A backup or a restore is over at some point, whatever becomes of the server.
WorkEnds == \A w \in Works : (work = w) ~> (work # w)
=============================================================================
