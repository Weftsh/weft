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
(* What a server is to run is put together each time it asks. Where that   *)
(* cannot be done, as when the bucket's key no longer opens or the         *)
(* backup's record has no size and SHA-256, the control plane ends the     *)
(* work as failed by itself (`work_to_run` in                              *)
(* `crates/application/src/marketplace_backups.rs`), also where the server *)
(* was told of it before and runs it by now. The server then stops it, as  *)
(* it is asked for it no more.                                             *)
(*                                                                         *)
(* A service with a schedule is backed up by itself. Every control plane   *)
(* looks once a minute for what is due, and then takes its turn under the  *)
(* service's row, which may be minutes later: it moves the mark, the next  *)
(* minute that is due, past this one, and in the same step begins a backup *)
(* where the table lets it. Here the schedule names every minute there is, *)
(* the most it can ask.                                                    *)
(*                                                                         *)
(* A server stops what it runs by the end it was told: a condition on the  *)
(* runtime that runs these (`service_commands.rs` in                       *)
(* `crates/adapters/runc/src`, decision 2063), see `Outlives`. Its agent   *)
(* (`bins/agent/src/services/work.rs`) may die at any point, and the       *)
(* command goes on without it. So it writes down which work it begins      *)
(* before it begins, and the next agent stops what is left before anything *)
(* else, and says that the work failed. A backup is said to be done once   *)
(* its whole dump is in the bucket.                                        *)
(*                                                                         *)
(* A restore first fetches and checks the dump, which nothing can stop     *)
(* halfway: where its work is over meanwhile, its command never begins.    *)
(* That fills a database beside the old one and takes its place in one     *)
(* step. The agent removes what one that did not end well left (`Tidy`,    *)
(* `bins/agent/src/services/restoring.rs`).                                *)
(*                                                                         *)
(* Each flag is a naive version the checks must catch:                     *)
(*   Unruled   a backup or a restore begins wherever the service stands    *)
(*   Unnamed   a server's word that work ended does not say which          *)
(*   Endless   work has no end but the server's word                       *)
(*   Outlives  a server goes on with work past its end                     *)
(*   Unmarked  a look goes by the clock, and keeps no mark of the last     *)
(*             minute                                                      *)
(*   Forgets   an agent keeps in memory alone which work it began          *)
(*   Leaves    an agent that starts says and begins what it is to, and     *)
(*             does not first stop what the one before it left             *)
(*   Hasty     a backup is said to be done as its command ends, before the *)
(*             dump is in the bucket                                       *)
(*   Beside    an agent begins what it is told while one that it is asked  *)
(*             for no more still runs                                      *)
(*   Late      a restore whose end came while its dump was fetched begins  *)
(*             its command all the same                                    *)
(*   Untidied  nobody removes what a restore that did not end well left    *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS MaxWorks, MaxMinutes, Unruled, Unnamed, Endless, Outlives, Unmarked, Forgets, Leaves, Hasty, Beside,
          Late, Untidied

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
    fetching, \* the restores whose dump the agent there now fetches: none of them has touched the database
    running,  \* the works whose command runs in the service now
    followed, \* those of them that the agent there now began: any other was left by one that died
    taken,    \* the works an agent there wrote down as begun, each before it began
    starts,   \* starts[w]: how often work w was begun
    kept,     \* the backups whose whole dump is in the bucket
    said,     \* what the server said of each work it ended and has not been heard on: <<number, whether it did it>>
    half,     \* there is a part of what a restore puts back beside the database, or in its place
    records,  \* records[w]: the record of the backup work w makes
    now,      \* the minute it is
    due,      \* the mark: the next minute the schedule names that no turn was taken for
    found,    \* the control planes whose look found the service due, and which have yet to take its turn
    set,      \* the minute the schedule was last given or changed in, 0 for before the first
    at        \* at[w]: the minute in which the schedule began work w, 0 for a person's

clock == <<now, due, found, set>>
agent == <<fetching, running, followed, taken, starts, kept>>
vars == <<status, work, kind, begun, agent, said, half, records, at, clock>>

Has(from, on) == \E t \in Transitions : t[1] = from /\ t[2] = on
After(from, on) == (CHOOSE t \in Transitions : t[1] = from /\ t[2] = on)[3]

Init ==
    /\ status = "provisioning"
    /\ work = 0
    /\ kind = [w \in Works |-> "none"]
    /\ begun = 0
    /\ fetching = {}
    /\ running = {}
    /\ followed = {}
    /\ taken = {}
    /\ starts = [w \in Works |-> 0]
    /\ kept = {}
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
    /\ UNCHANGED <<work, kind, begun, agent, said, half, records, at, clock>>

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
    /\ UNCHANGED <<agent, said, half>>

Asks(k) == Begin(k, 0) /\ UNCHANGED clock

\* A control plane reads which services are due. It may take the turn at once, or minutes later.
Look(p) ==
    /\ p \notin found
    /\ Unmarked \/ due <= now
    /\ found' = found \cup {p}
    /\ UNCHANGED <<status, work, kind, begun, agent, said, half, records, at, now, due, set>>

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
               ELSE UNCHANGED <<status, work, kind, begun, agent, said, half, records, at>>
       ELSE UNCHANGED <<status, work, kind, begun, agent, said, half, records, at, due>>
    /\ UNCHANGED <<now, set>>

\* The schedule is given, or changed: it counts from now on.
Schedules ==
    /\ due' = now + 1
    /\ set' = now
    /\ UNCHANGED <<status, work, kind, begun, agent, said, half, records, at, now, found>>

Tick ==
    /\ now < MaxMinutes
    /\ now' = now + 1
    /\ UNCHANGED <<status, work, kind, begun, agent, said, half, records, at, due, found, set>>

\* Nothing runs that an agent before this one began.
NothingLeft == Leaves \/ running \subseteq followed

\* Nothing runs that this agent began: what it is asked for no more, it has stopped. One that goes on past its end is
\* over to the server that lets it.
NoneUnderWay == Beside \/ Outlives \/ (running \cap followed = {} /\ (Late \/ fetching = {}))

\* The server reads what it is asked to run, writes it down and starts it: a backup's command, or a restore's fetch.
Take(w) ==
    /\ w = work
    /\ w \notin taken
    /\ NothingLeft
    /\ NoneUnderWay
    /\ taken' = taken \cup {w}
    /\ IF kind[w] = "restore"
       THEN fetching' = fetching \cup {w} /\ UNCHANGED <<running, followed>>
       ELSE running' = running \cup {w} /\ followed' = followed \cup {w} /\ UNCHANGED fetching
    /\ starts' = [starts EXCEPT ![w] = IF @ < 2 THEN @ + 1 ELSE @]
    /\ UNCHANGED <<status, work, kind, begun, kept, said, half, records, at, clock>>

\* The dump is what the record says it is, and the restore's command begins.
Reads(w) ==
    /\ w \in fetching
    /\ fetching' = fetching \ {w}
    /\ running' = running \cup {w}
    /\ followed' = followed \cup {w}
    /\ half' = TRUE
    /\ UNCHANGED <<status, work, kind, begun, taken, starts, kept, said, records, at, clock>>

\* The dump is not there or not that one, or its work is asked for no more: its command never runs, and it has failed.
Refuse(w) ==
    /\ w \in fetching
    /\ fetching' = fetching \ {w}
    /\ said' = said \cup {<<w, FALSE>>}
    /\ UNCHANGED <<status, work, kind, begun, running, followed, taken, starts, kept, half, records, at, clock>>

\* The whole of what a backup's command wrote is in the bucket.
Keep(w) ==
    /\ w \in running \cap followed
    /\ kind[w] = "backup"
    /\ w \notin kept
    /\ kept' = kept \cup {w}
    /\ UNCHANGED <<status, work, kind, begun, fetching, running, followed, taken, starts, said, half, records, at, clock>>

\* It ends, done or not, and the server says so.
End(w, did) ==
    /\ w \in running \cap followed
    /\ did /\ kind[w] = "backup" => Hasty \/ w \in kept
    /\ running' = running \ {w}
    /\ followed' = followed \ {w}
    /\ said' = said \cup {<<w, did>>}
    /\ half' = IF kind[w] = "restore" /\ did THEN FALSE ELSE half
    /\ UNCHANGED <<status, work, kind, begun, fetching, taken, starts, kept, records, at, clock>>

\* The agent dies, in the middle of work or right after it, and another starts. Its commands go on, its fetch does not.
Die ==
    /\ taken # {}
    /\ fetching' = {}
    /\ followed' = {}
    /\ taken' = IF Forgets THEN {} ELSE taken
    /\ UNCHANGED <<status, work, kind, begun, running, starts, kept, said, half, records, at, clock>>

\* The agent stops what one before it left.
Stop ==
    /\ running \ followed # {}
    /\ running' = running \cap followed
    /\ UNCHANGED <<status, work, kind, begun, fetching, followed, taken, starts, kept, said, half, records, at, clock>>

\* It is asked to run what one before it began, and says that it failed. That one may have said how it ended, and the
\* word may be on its way yet.
Admit(w) ==
    /\ w = work
    /\ w \in taken \ (followed \cup fetching)
    /\ NothingLeft
    /\ said' = said \cup {<<w, FALSE>>}
    /\ UNCHANGED <<status, work, kind, begun, agent, half, records, at, clock>>

\* The agent removes what a restore that did not end well left beside the database, once nothing of it runs.
Tidy ==
    /\ ~Untidied
    /\ half
    /\ running = {}
    /\ half' = FALSE
    /\ UNCHANGED <<status, work, kind, begun, agent, said, records, at, clock>>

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
    /\ UNCHANGED <<kind, begun, agent, half, at, clock>>

\* The control plane cannot hand the work in hand out, and ends it. Its server may run it by now, and learns of this later:
\* it goes on until then, and may still say how it ended.
GiveUp ==
    /\ work # 0
    /\ status' = After(status, EndOf(kind[work], FALSE))
    /\ records' = Record(work, FALSE)
    /\ work' = 0
    /\ UNCHANGED <<kind, begun, agent, said, half, at, clock>>

\* The work in hand passes its end. The server, told when that is, has stopped it, also where its agent died.
Lapse ==
    /\ ~Endless
    /\ work # 0
    /\ status' = After(status, EndOf(kind[work], FALSE))
    /\ records' = Record(work, FALSE)
    /\ work' = 0
    /\ running' = IF Outlives THEN running ELSE running \ {work}
    /\ followed' = IF Outlives THEN followed ELSE followed \ {work}
    /\ fetching' = IF Late THEN fetching ELSE fetching \ {work}
    /\ UNCHANGED <<kind, begun, taken, starts, kept, said, half, at, clock>>

Next ==
    \/ \E on \in {"started", "failed", "stopped"} : Turns(on)
    \/ \E k \in Kinds : Asks(k)
    \/ \E w \in Works : Take(w) \/ Reads(w) \/ Refuse(w) \/ Keep(w) \/ Admit(w)
    \/ \E w \in Works, did \in BOOLEAN : End(w, did) \/ Hear(w, did)
    \/ Die
    \/ Stop
    \/ Tidy
    \/ GiveUp
    \/ Lapse
    \/ \E p \in Planes : Look(p) \/ Turn(p)
    \/ Schedules
    \/ Tick

Drops == \E w \in Works : w # work /\ End(w, FALSE)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Lapse) /\ WF_vars(Drops) /\ WF_vars(Stop) /\ WF_vars(Tidy)
    /\ \A p \in Planes : WF_vars(Look(p)) /\ WF_vars(Turn(p))

TypeOK ==
    /\ status \in Statuses
    /\ work \in 0..MaxWorks
    /\ kind \in [Works -> Kinds \cup {"none"}]
    /\ begun \in 0..MaxWorks
    /\ fetching \subseteq Works
    /\ running \subseteq Works
    /\ followed \subseteq running
    /\ taken \subseteq Works
    /\ starts \in [Works -> 0..2]
    /\ kept \subseteq Works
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

\* What a server is asked to run it runs once, however often its agent starts again.
RunsOnce == \A w \in Works : starts[w] <= 1

\* Once a backup or a restore was said to have failed, nothing of it runs any more.
FailedIsOver == \A w \in Works : <<w, FALSE>> \in said => w \notin running \cup fetching

\* A backup is complete only where the whole of it is in the bucket.
CompleteIsKept == \A w \in Works : records[w] = "complete" => w \in kept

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

\* What a restore that did not end well left is gone at some point, whatever became of its agent.
HalfGoes == half ~> ~half
=============================================================================
