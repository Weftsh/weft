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
(* A service with a schedule is backed up by itself. Every control plane   *)
(* looks once a minute for what is due, and then takes its turn under the  *)
(* service's row, which may be minutes later: it moves the mark, the next  *)
(* minute that is due, past this one, and in the same step begins a backup *)
(* where the table lets it. Here the schedule names every minute there is, *)
(* the most it can ask.                                                    *)
(*                                                                         *)
(* A server stops what it runs by the end it was told, and one that starts *)
(* again stops what was left. Both are conditions on the runtime that runs *)
(* these (`crates/adapters/runc/src/service_commands.rs`, decision 2063):  *)
(* see `Outlives` and `Die`.                                               *)
(*                                                                         *)
(* Each flag is a naive version the checks must catch:                     *)
(*   Unruled   a backup or a restore begins wherever the service stands    *)
(*   Unnamed   a server's word that work ended does not say which          *)
(*   Endless   work has no end but the server's word                       *)
(*   Outlives  a server goes on with work past its end                     *)
(*   Unmarked  a look goes by the clock, and keeps no mark of the last     *)
(*             minute                                                      *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS MaxWorks, MaxMinutes, Unruled, Unnamed, Endless, Outlives, Unmarked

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
Minutes == 1..MaxMinutes
Planes == {"one", "other"}

VARIABLES
    status,   \* where the control plane has the service
    work,     \* the number of the work in hand, 0 when there is none
    kind,     \* kind[w]: what work w is, "none" before it began
    begun,    \* how many works have begun
    running,  \* the works the server is running now
    taken,    \* the works the server has started, which it starts once
    said,     \* what the server said of each work it ended and has not been heard on: <<number, whether it did it>>
    half,     \* the database is part what it was and part what is being restored
    records,  \* records[w]: the record of the backup work w makes
    now,      \* the minute it is
    due,      \* the mark: the next minute the schedule names that no turn was taken for
    found,    \* the control planes whose look found the service due, and which have yet to take its turn
    set,      \* the minute the schedule was last given or changed in, 0 for before the first
    at        \* at[w]: the minute in which the schedule began work w, 0 for a person's

clock == <<now, due, found, set>>
vars == <<status, work, kind, begun, running, taken, said, half, records, at, clock>>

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
    /\ now = 1
    /\ due = 1
    /\ found = {}
    /\ set = 0
    /\ at = [w \in Works |-> 0]

\* What a server says of the service itself, its work aside.
Turns(on) ==
    /\ Has(status, on)
    /\ status' = After(status, on)
    /\ UNCHANGED <<work, kind, begun, running, taken, said, half, records, at, clock>>

Began(k) == IF k = "backup" THEN "backup_began" ELSE "restore_began"
During(k) == IF k = "backup" THEN "backing_up" ELSE "restoring"

\* One begins: in minute `by` by the schedule, or 0, as a person asked for it.
Begin(k, by) ==
    /\ begun < MaxWorks
    /\ Unruled \/ Has(status, Began(k))
    /\ status \notin {"provisioning", "stopped"}
    /\ status' = During(k)
    /\ begun' = begun + 1
    /\ work' = begun + 1
    /\ kind' = [kind EXCEPT ![begun + 1] = k]
    /\ records' = [records EXCEPT ![begun + 1] = IF k = "backup" THEN "pending" ELSE "none"]
    /\ at' = [at EXCEPT ![begun + 1] = by]
    /\ UNCHANGED <<running, taken, said, half>>

Asks(k) == Begin(k, 0) /\ UNCHANGED clock

\* A control plane reads which services are due. It may take the turn at once, or minutes later.
Look(p) ==
    /\ p \notin found
    /\ Unmarked \/ due <= now
    /\ found' = found \cup {p}
    /\ UNCHANGED <<status, work, kind, begun, running, taken, said, half, records, at, now, due, set>>

CanBackUp == begun < MaxWorks /\ Has(status, "backup_began")

\* The turn, with the service's row held: what is due is read again, the mark is moved past this minute, and the backup
\* begins where it can. Where it cannot, the minute is passed over. After minutes nobody looked in, one turn is for all.
Turn(p) ==
    /\ p \in found
    /\ found' = found \ {p}
    /\ IF Unmarked \/ due <= now
       THEN /\ due' = IF Unmarked THEN due ELSE now + 1
            /\ IF CanBackUp
               THEN Begin("backup", now)
               ELSE UNCHANGED <<status, work, kind, begun, running, taken, said, half, records, at>>
       ELSE UNCHANGED <<status, work, kind, begun, running, taken, said, half, records, at, due>>
    /\ UNCHANGED <<now, set>>

\* The schedule is given, or changed: it counts from now on.
Schedules ==
    /\ due' = now + 1
    /\ set' = now
    /\ UNCHANGED <<status, work, kind, begun, running, taken, said, half, records, at, now, found>>

Tick ==
    /\ now < MaxMinutes
    /\ now' = now + 1
    /\ UNCHANGED <<status, work, kind, begun, running, taken, said, half, records, at, due, found, set>>

\* The server reads what it is asked to run, and starts it. A restore replaces the database as it goes.
Take(w) ==
    /\ w = work
    /\ w \notin taken
    /\ taken' = taken \cup {w}
    /\ running' = running \cup {w}
    /\ half' = (half \/ kind[w] = "restore")
    /\ UNCHANGED <<status, work, kind, begun, said, records, at, clock>>

\* It ends, done or not, and the server says so.
End(w, did) ==
    /\ w \in running
    /\ running' = running \ {w}
    /\ said' = said \cup {<<w, did>>}
    /\ half' = IF kind[w] = "restore" /\ did THEN FALSE ELSE half
    /\ UNCHANGED <<status, work, kind, begun, taken, records, at, clock>>

\* The server dies, and starts again with none of what it was running, which it says nothing of.
Die ==
    /\ running # {}
    /\ running' = {}
    /\ UNCHANGED <<status, work, kind, begun, taken, said, half, records, at, clock>>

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
    /\ UNCHANGED <<kind, begun, running, taken, half, at, clock>>

\* The work in hand passes its end. The server, told when that is, has stopped it.
Lapse ==
    /\ ~Endless
    /\ work # 0
    /\ status' = After(status, EndOf(kind[work], FALSE))
    /\ records' = Record(work, FALSE)
    /\ work' = 0
    /\ running' = IF Outlives THEN running ELSE running \ {work}
    /\ UNCHANGED <<kind, begun, taken, said, half, at, clock>>

Next ==
    \/ \E on \in {"started", "failed", "stopped"} : Turns(on)
    \/ \E k \in Kinds : Asks(k)
    \/ \E w \in Works : Take(w)
    \/ \E w \in Works, did \in BOOLEAN : End(w, did) \/ Hear(w, did)
    \/ Die
    \/ Lapse
    \/ \E p \in Planes : Look(p) \/ Turn(p)
    \/ Schedules
    \/ Tick

Spec == Init /\ [][Next]_vars /\ WF_vars(Lapse) /\ \A p \in Planes : WF_vars(Look(p)) /\ WF_vars(Turn(p))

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
    /\ now \in Minutes
    /\ due \in 1..(MaxMinutes + 1)
    /\ found \subseteq Planes
    /\ set \in 0..MaxMinutes
    /\ at \in [Works -> 0..MaxMinutes]

\* One at a time: a backup never reads the database a restore is writing, and no two restores write it at once.
OneAtATime == Cardinality(running) <= 1
NoneReadsHalf == half => \A w \in running : kind[w] # "backup"

\* A service said to be running, or being backed up, holds a whole database.
RunningIsWhole == status \in {"running", "backing_up", "stopped"} => ~half

\* A backup's record stands as pending only while it is the work in hand.
PendingIsInHand == \A w \in Works : records[w] = "pending" => w = work

\* The schedule begins one backup in a minute at most, whoever looks: so one, too, for all the minutes nobody looked in.
OneInAMinute == \A v, w \in Works : at[v] # 0 /\ at[v] = at[w] => v = w

\* A schedule that was changed begins nothing for a minute before the change, or the one it was made in.
CountsFromTheChange == [][\A w \in Works : at'[w] # at[w] => now > set]_vars

\* What is due is passed over only where the table lets no backup begin.
BeginsWhatIsDue == [][due <= now /\ due' > now /\ set' = set /\ CanBackUp => begun' = begun + 1]_vars

\* What is due has its turn at some point.
DueHasItsTurn == (due <= now) ~> (due > now)

\* Every step the control plane takes is one of the table's.
StepsInTable ==
    [][status' # status => \E t \in Transitions : t[1] = status /\ t[3] = status']_vars

\* A backup or a restore is over at some point, whatever becomes of the server.
WorkEnds == \A w \in Works : (work = w) ~> (work # w)
=============================================================================
