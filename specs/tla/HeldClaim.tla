------------------------------ MODULE HeldClaim ------------------------------
(***************************************************************************)
(* The agent's held claim (decision 0003, decision 0043): the agent asks   *)
(* for work, and the control plane, finding none, holds the call open      *)
(* until something of the agent's team changes (a build queued, a deploy   *)
(* gone live, a domain added) or the hold runs out. The agent then reads   *)
(* the routing table and claims again. Control planes share one store;     *)
(* each holds the claims that reached it, and hears of a change made on    *)
(* another through the store (Postgres NOTIFY), later.                     *)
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
(* long as it takes, with no claim held. It reads the routing table        *)
(* meanwhile (a member removed or a firewall rule waits for no build), and *)
(* again once the job has ended; nothing is owed by the job's end either.  *)
(*                                                                         *)
(* Mode "held": subscribe, then read; announce after the write; read the   *)
(* table while a job runs. The naive versions: "unordered" reads before it *)
(* subscribes, "local" never tells the other control planes, "early"       *)
(* announces before it writes, "busy" reads nothing while a job runs (the  *)
(* previous version).                                                      *)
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
    at,         \* the control plane holding the agent's claim
    sub,        \* the counter the claim recorded
    read        \* what the claim's read of the store found

vars == <<news, seen, owed, early, version, notify, pc, at, sub, read>>

TypeOK ==
    /\ news \in 0..MaxNews /\ seen \in 0..MaxNews /\ read \in 0..MaxNews
    /\ owed \in [Instances -> 0..MaxNews]
    /\ early \in [Instances -> 0..MaxNews]
    /\ version \in [Instances -> Nat]
    /\ notify \in [Instances -> Nat]
    /\ pc \in {"idle", "subscribed", "checked", "waiting", "answered", "working"}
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
    /\ UNCHANGED <<seen, early, version, notify, pc, at, sub, read>>

Announce(i) ==
    /\ owed[i] > 0
    /\ owed' = [owed EXCEPT ![i] = @ - 1]
    /\ Bump(i)
    /\ UNCHANGED <<news, seen, early, pc, at, sub, read>>

(* Mode "early": announced first, written after. *)
AnnounceEarly(i) ==
    /\ Mode = "early"
    /\ Writes < MaxNews
    /\ early' = [early EXCEPT ![i] = @ + 1]
    /\ Bump(i)
    /\ UNCHANGED <<news, seen, owed, pc, at, sub, read>>

WriteLate(i) ==
    /\ early[i] > 0
    /\ early' = [early EXCEPT ![i] = @ - 1]
    /\ news' = news + 1
    /\ UNCHANGED <<seen, owed, version, notify, pc, at, sub, read>>

(* A notification from another control plane arrives (Postgres delivers it in its own time). *)
Deliver(i) ==
    /\ notify[i] > 0
    /\ notify' = [notify EXCEPT ![i] = @ - 1]
    /\ version' = [version EXCEPT ![i] = @ + 1]
    /\ UNCHANGED <<news, seen, owed, early, pc, at, sub, read>>

(* The agent's claim reaches a control plane, which records its counter... *)
Subscribe(i) ==
    /\ \/ pc = "idle" /\ Mode # "unordered" /\ at' = i
       \/ pc = "checked" /\ at' = at
    /\ sub' = version[at']
    /\ pc' = IF pc = "idle" THEN "subscribed" ELSE "waiting"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, read>>

(* ... and reads the store: a job to claim, or a table that moved, answers at once. *)
Check(i) ==
    /\ \/ pc = "subscribed" /\ at' = at
       \/ pc = "idle" /\ Mode = "unordered" /\ at' = i
    /\ read' = news
    /\ pc' = IF news > seen THEN "answered" ELSE IF pc = "idle" THEN "checked" ELSE "waiting"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, sub>>

(* The counter moved: the hold ends, and the agent is told to look again. *)
Wake ==
    /\ pc = "waiting"
    /\ version[at] > sub
    /\ pc' = "answered"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, at, sub, read>>

(* The hold runs out. It may happen at any moment, and nothing relies on it. *)
Timeout ==
    /\ pc = "waiting"
    /\ pc' = "answered"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, at, sub, read>>

(* Answered, the agent reads the routing table (and the next claim reads the queue): it has seen every write so far. *)
Sync ==
    /\ pc = "answered"
    /\ seen' = news
    /\ pc' = "idle"
    /\ UNCHANGED <<news, owed, early, version, notify, at, sub, read>>

(* The answer holds a job, and the agent works on it... *)
Work ==
    /\ pc = "answered"
    /\ pc' = "working"
    /\ UNCHANGED <<news, seen, owed, early, version, notify, at, sub, read>>

(* ... reading the routing table every few seconds meanwhile... *)
SyncWhileWorking ==
    /\ pc = "working"
    /\ Mode # "busy"
    /\ seen' = news
    /\ UNCHANGED <<news, owed, early, version, notify, pc, at, sub, read>>

(* ... until it ends, however long that takes, and the agent reads the table before it claims again. *)
Finish ==
    /\ pc = "working"
    /\ seen' = news
    /\ pc' = "idle"
    /\ UNCHANGED <<news, owed, early, version, notify, at, sub, read>>

Next ==
    \/ \E i \in Instances :
        Write(i) \/ Announce(i) \/ AnnounceEarly(i) \/ WriteLate(i) \/ Deliver(i) \/ Subscribe(i) \/ Check(i)
    \/ Wake \/ Timeout \/ Sync \/ Work \/ SyncWhileWorking \/ Finish

(* Fair to everything but the timeout and a job's end: news must reach the agent without either. *)
Fairness ==
    /\ \A i \in Instances :
        /\ WF_vars(Write(i)) /\ WF_vars(Announce(i)) /\ WF_vars(AnnounceEarly(i))
        /\ WF_vars(WriteLate(i)) /\ WF_vars(Deliver(i))
    /\ WF_vars(\E i \in Instances : Subscribe(i) \/ Check(i))
    /\ WF_vars(Wake) /\ WF_vars(Sync) /\ WF_vars(SyncWhileWorking)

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
