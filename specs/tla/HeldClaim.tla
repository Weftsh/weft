------------------------------ MODULE HeldClaim ------------------------------
(***************************************************************************)
(* The agent's held claim (decision 0003, decision 0043): the agent asks   *)
(* for work, and the control plane, finding none, holds the call open      *)
(* until something of the agent's team changes (a build queued, a deploy   *)
(* gone live, a domain added) or the hold runs out. The agent then reads   *)
(* the routing table and claims again; after a hold that ran out it may    *)
(* claim again without reading, as its claim says which table it has, and  *)
(* every look compares the two. Control planes share one store; each holds *)
(* the claims that reached it, and hears of a change made on another       *)
(* through the store (Postgres NOTIFY), later.                             *)
(*                                                                         *)
(* A write is a change in the store (`news`) and an announcement owed by   *)
(* the control plane that made it. Announcing bumps that control plane's   *)
(* own counter and sends a notification to every other one, which bumps    *)
(* theirs when it arrives. A held claim records its control plane's        *)
(* counter, reads the store, and waits for the counter to move. The hold   *)
(* may run out at any moment, and nothing is owed to it: a design that     *)
(* leaves news waiting on the timeout breaks `EveryChangeSeen`.            *)
(*                                                                         *)
(* An answer may hold a job, a build say, which the agent works on for as  *)
(* long as it takes, with no claim held. The job is handed out before the  *)
(* table is compared, so that answer says nothing of the table: the agent  *)
(* reads it as the job starts and all the while it runs (a member removed  *)
(* or a firewall rule waits for no build), and again once it has ended;    *)
(* nothing is owed by the job's end either. Nor does an answer at once     *)
(* with nothing say anything of the table: that control plane is stopping, *)
(* or holds no claims, and has compared nothing.                           *)
(*                                                                         *)
(* Mode "held": subscribe, then read; announce after the write; read the   *)
(* table while a job runs. The naive versions: "unordered" reads before it *)
(* subscribes, "local" never tells the other control planes, "early"       *)
(* announces before it writes, "busy" reads nothing while a job runs (as   *)
(* it was), "trusts-any" claims again without reading after any answer.    *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Instances,  \* control planes sharing one store
    MaxNews,    \* how many writes the model makes
    Mode

VARIABLES
    news,       \* writes in the store so far
    seen,       \* writes the agent has read (its routing table and claims)
    owed,       \* each control plane: announcements it owes for writes it made
    early,      \* each control plane, mode "early": writes it has announced and not yet made
    version,    \* each control plane: its counter of announcements heard
    notify,     \* each control plane: notifications on their way to it
    pc,         \* the agent: "idle", "subscribed", "checked" (mode "unordered"), "waiting", "answered", "working"
    said,       \* the last answer: "changed", "job", "ran out" (held, then nothing) or "at once" (nothing, not held)
    at,         \* the control plane holding the agent's claim
    sub,        \* the counter the claim recorded
    read        \* what the claim's read of the store found

vars == <<news, seen, owed, early, version, notify, pc, said, at, sub, read>>

TypeOK ==
    /\ news \in 0..MaxNews /\ seen \in 0..MaxNews /\ read \in 0..MaxNews
    /\ owed \in [Instances -> 0..MaxNews]
    /\ early \in [Instances -> 0..MaxNews]
    /\ version \in [Instances -> Nat]
    /\ notify \in [Instances -> Nat]
    /\ pc \in {"idle", "subscribed", "checked", "waiting", "answered", "working"}
    /\ said \in {"changed", "job", "ran out", "at once"}
    /\ at \in Instances
    /\ sub \in Nat

Sum(f) == LET S[s \in SUBSET Instances] ==
              IF s = {} THEN 0 ELSE LET i == CHOOSE i \in s : TRUE IN f[i] + S[s \ {i}]
          IN S[Instances]

(* Writes made or announced: in mode "early", one announced is on its way to the store. *)
Writes == news + Sum(early)

Init ==
    /\ news = 0 /\ seen = 0 /\ read = 0
    /\ owed = [i \in Instances |-> 0]
    /\ early = [i \in Instances |-> 0]
    /\ version = [i \in Instances |-> 0]
    /\ notify = [i \in Instances |-> 0]
    /\ pc = "idle"
    /\ said = "changed"
    /\ at \in Instances
    /\ sub = 0

(* A control plane's counter moves, and the others are told (unless mode "local"). *)
Bump(i) ==
    /\ version' = [version EXCEPT ![i] = @ + 1]
    /\ notify' = IF Mode = "local" THEN notify
                 ELSE [j \in Instances |-> IF j = i THEN notify[j] ELSE notify[j] + 1]

(* A request on control plane i changes something of the agent's team: the store first, the announcement owed. *)
Write(i) ==
    /\ Mode # "early"
    /\ news < MaxNews
    /\ news' = news + 1
    /\ owed' = [owed EXCEPT ![i] = @ + 1]
    /\ UNCHANGED <<seen, early, version, notify, pc, said, at, sub, read>>

Announce(i) ==
    /\ owed[i] > 0
    /\ owed' = [owed EXCEPT ![i] = @ - 1]
    /\ Bump(i)
    /\ UNCHANGED <<news, seen, early, pc, said, at, sub, read>>

(* Mode "early": announced first, written after. *)
AnnounceEarly(i) ==
    /\ Mode = "early"
    /\ Writes < MaxNews
    /\ early' = [early EXCEPT ![i] = @ + 1]
    /\ Bump(i)
    /\ UNCHANGED <<news, seen, owed, pc, said, at, sub, read>>

WriteLate(i) ==
    /\ early[i] > 0
    /\ early' = [early EXCEPT ![i] = @ - 1]
    /\ news' = news + 1
    /\ UNCHANGED <<seen, owed, version, notify, pc, said, at, sub, read>>

(* A notification from another control plane arrives (Postgres delivers it in its own time). *)
Deliver(i) ==
    /\ notify[i] > 0
    /\ notify' = [notify EXCEPT ![i] = @ - 1]
    /\ version' = [version EXCEPT ![i] = @ + 1]
    /\ UNCHANGED <<news, seen, owed, early, pc, said, at, sub, read>>

(* The agent's claim reaches a control plane, which records its counter... *)
Subscribe(i) ==
    /\ \/ pc = "idle" /\ Mode # "unordered" /\ at' = i
       \/ pc = "checked" /\ at' = at
    /\ sub' = version[at']
    /\ pc' = IF pc = "idle" THEN "subscribed" ELSE "waiting"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, said, read>>

(* ... and reads the store: a table that is not the agent's is answered at once... *)
Check(i) ==
    /\ \/ pc = "subscribed" /\ at' = at
       \/ pc = "idle" /\ Mode = "unordered" /\ at' = i
    /\ read' = news
    /\ pc' = IF news > seen THEN "answered" ELSE IF pc = "idle" THEN "checked" ELSE "waiting"
    /\ said' = IF news > seen THEN "changed" ELSE said
    /\ UNCHANGED <<news, seen, owed, early, version, notify, sub>>

(* ... but a job there is to claim goes first, whatever the table is by now. *)
GiveJob ==
    /\ pc = "subscribed"
    /\ pc' = "answered" /\ said' = "job"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, at, sub, read>>

(* A control plane that is stopping, or that holds no claims, has nothing to give and compares no table. *)
AtOnce ==
    /\ pc = "subscribed"
    /\ pc' = "answered" /\ said' = "at once"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, at, sub, read>>

(* The counter moved: the control plane looks again, watching from there. *)
Wake ==
    /\ pc = "waiting"
    /\ version[at] > sub
    /\ pc' = "subscribed"
    /\ sub' = version[at]
    /\ UNCHANGED <<news, seen, owed, early, version, notify, said, at, read>>

(* The hold runs out. It may happen at any moment, and nothing relies on it. *)
Timeout ==
    /\ pc = "waiting"
    /\ pc' = "answered" /\ said' = "ran out"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, at, sub, read>>

(* Answered, the agent reads the routing table (and the next claim reads the queue): it has seen every write so far. *)
Sync ==
    /\ pc = "answered" /\ said # "job"
    /\ seen' = news
    /\ pc' = "idle"
    /\ UNCHANGED <<news, owed, early, version, notify, said, at, sub, read>>

(* After a hold that ran out it may as well claim again with the table it has: the next claim's look compares it. *)
ClaimAgain ==
    /\ pc = "answered"
    /\ said = "ran out" \/ (Mode = "trusts-any" /\ said # "job")
    /\ pc' = "idle"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, said, at, sub, read>>

(* The answer holds a job, and the agent works on it... *)
Work ==
    /\ pc = "answered" /\ said = "job"
    /\ pc' = "working"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, said, at, sub, read>>

(* ... reading the routing table as it starts and every few seconds meanwhile... *)
SyncWhileWorking ==
    /\ pc = "working"
    /\ Mode # "busy"
    /\ seen' = news
    /\ UNCHANGED <<news, owed, early, version, notify, pc, said, at, sub, read>>

(* ... until it ends, however long that takes, and the agent reads the table before it claims again. *)
Finish ==
    /\ pc = "working"
    /\ seen' = IF Mode = "trusts-any" THEN seen ELSE news
    /\ pc' = "idle"
    /\ UNCHANGED <<news, owed, early, version, notify, said, at, sub, read>>

Next ==
    \/ \E i \in Instances :
        Write(i) \/ Announce(i) \/ AnnounceEarly(i) \/ WriteLate(i) \/ Deliver(i) \/ Subscribe(i) \/ Check(i)
    \/ GiveJob \/ AtOnce \/ Wake \/ Timeout \/ Sync \/ ClaimAgain \/ Work \/ SyncWhileWorking \/ Finish

(* Fair to everything but the timeout and a job's end: news must reach the agent without either. *)
Fairness ==
    /\ \A i \in Instances :
        /\ WF_vars(Write(i)) /\ WF_vars(Announce(i)) /\ WF_vars(AnnounceEarly(i))
        /\ WF_vars(WriteLate(i)) /\ WF_vars(Deliver(i))
    /\ WF_vars(\E i \in Instances : Subscribe(i) \/ Check(i))
    /\ WF_vars(Wake) /\ WF_vars(Sync) /\ WF_vars(Work) /\ WF_vars(SyncWhileWorking)

Spec == Init /\ [][Next]_vars /\ Fairness

(* A held claim never sleeps through news: a write after its read always has an announcement on its way to it. *)
WillWake ==
    \/ version[at] > sub
    \/ notify[at] > 0
    \/ \E i \in Instances : owed[i] > 0 /\ (Mode # "local" \/ i = at)

NeverSleepsOnNews == (pc = "waiting" /\ Writes > read) => WillWake

(* Every write reaches the agent, without waiting for a hold to run out or a job to end. *)
EveryChangeSeen == \A n \in 1..MaxNews : (news >= n) ~> (seen >= n)
=============================================================================
