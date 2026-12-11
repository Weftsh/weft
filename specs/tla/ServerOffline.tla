---------------------------- MODULE ServerOffline ----------------------------
(***************************************************************************)
(* A server going offline and coming back, told to its team once each      *)
(* (decisions 0074 and 0177; ServerStore::went_offline and came_back,      *)
(* crates/application/src/offline.rs).                                     *)
(*                                                                         *)
(* The server's agent calls the control plane, or time passes without a    *)
(* call: half a minute makes it quiet, a minute gone. Every control plane  *)
(* looks at the server every half minute, with no lock between them: it    *)
(* reads what it can (how long since the last call, how many calls, what   *)
(* the team was last told and the calls then) and, when they disagree,     *)
(* asks the store to change what the team was told. The one whose change   *)
(* the store makes writes the entry in the activity log. A server quiet    *)
(* whose router does not answer has failed: a control plane's failover     *)
(* pass starts its apps elsewhere, and one whose move took asks the store  *)
(* to tell its team it went offline then, its last call the one the        *)
(* failure was judged by, without waiting for the minute.                  *)
(*                                                                         *)
(* Mode "correct": the store makes a change only if the team was last told *)
(* the other thing and, for a look, the server's calls as the store holds  *)
(* them then say the change is true: offline, gone; back, not gone and     *)
(* called since the call the team was told offline after. "stale": the     *)
(* store checks what the team was told, but takes the plane's word, read   *)
(* before, for the calls. "unlocked": a plane writes what it decided from  *)
(* its own read, checking nothing again. "minute": back is judged by the   *)
(* minute alone, as it was before a failover told anything. "untold": a    *)
(* failover tells the team nothing, as before (flow 176 in docs/e2e.md).   *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Planes,
    Calls,      \* how many times the agent may call again: keeps the model finite
    Mode

VARIABLES
    age,        \* how long since the agent last called: "recent", "quiet" (half a minute) or "gone" (a minute)
    calls,      \* how many times it has called again
    router,     \* whether the server's router answers from outside: one or the other for a whole behaviour
    told,       \* what the team was last told, as the store holds it: "online" or "offline"
    since,      \* calls when the team was last told offline: offline_since, the last call then
    log,        \* the activity log's entries for the server, oldest first
    wrong,      \* an entry was written that was not true when it was written
    moved,      \* a failover has started the server's apps elsewhere
    untold,     \* it has, and no offline entry has been written since
    seen,       \* seen[p]: what plane p read
    took,       \* took[p]: plane p's failover moved the apps, by a compare-and-set that took
    pc          \* pc[p]: "idle", "read" once it has read, or "failed" once its failover pass is done

vars == <<age, calls, router, told, since, log, wrong, moved, untold, seen, took, pc>>

Init ==
    /\ age = "recent"
    /\ calls = 0
    /\ router \in BOOLEAN
    /\ told = "online"
    /\ since = 0
    /\ log = <<>>
    /\ wrong = FALSE
    /\ moved = FALSE
    /\ untold = FALSE
    /\ seen = [p \in Planes |-> [age |-> "recent", calls |-> 0, told |-> "online", since |-> 0, moved |-> FALSE]]
    /\ took = [p \in Planes |-> FALSE]
    /\ pc = [p \in Planes |-> "idle"]

\* Time passes without a call.
Tick ==
    /\ age /= "gone"
    /\ age' = IF age = "recent" THEN "quiet" ELSE "gone"
    /\ UNCHANGED <<calls, router, told, since, log, wrong, moved, untold, seen, took, pc>>

\* The agent calls.
Call ==
    /\ calls < Calls
    /\ age' = "recent"
    /\ calls' = calls + 1
    /\ UNCHANGED <<router, told, since, log, wrong, moved, untold, seen, took, pc>>

Read(p) ==
    /\ pc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = [age |-> age, calls |-> calls, told |-> told, since |-> since, moved |-> moved]]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<age, calls, router, told, since, log, wrong, moved, untold, took>>

\* Whether what plane p read is a failed server whose apps are still on it.
Failing(p) == seen[p].age /= "recent" /\ ~router /\ ~seen[p].moved

\* What the plane's look asks for, from what it read: "offline", "online" or "none".
Wants(p) ==
    IF seen[p].told = "online" /\ seen[p].age = "gone" THEN "offline"
    ELSE IF seen[p].told = "offline" /\ seen[p].age /= "gone"
            /\ (Mode = "minute" \/ seen[p].calls > seen[p].since) THEN "online"
    ELSE "none"

\* Whether the store tells the team the server went offline, for a plane whose look read it gone.
MakesOffline ==
    CASE Mode = "unlocked" -> TRUE
      [] Mode = "stale" -> told = "online"
      [] OTHER -> told = "online" /\ age = "gone"

\* Whether the store tells the team the server went offline, for a failover whose move took: the failure was true when
\* the move's compare-and-set judged it, whatever the agent has done since.
MakesFailed ==
    CASE Mode = "unlocked" -> TRUE
      [] Mode = "untold" -> FALSE
      [] OTHER -> told = "online"

\* Whether the store tells the team the server is back.
MakesOnline ==
    CASE Mode = "unlocked" -> TRUE
      [] Mode = "stale" -> told = "offline"
      [] Mode = "minute" -> told = "offline" /\ age /= "gone"
      [] OTHER -> told = "offline" /\ age /= "gone" /\ calls > since

\* The store tells the team it went offline after the agent's `last` call: an entry, true only if `true`.
Offline(last, true) ==
    /\ told' = "offline"
    /\ since' = last
    /\ log' = Append(log, "offline")
    /\ wrong' = (wrong \/ ~true)
    /\ untold' = FALSE

\* The store tells the team it is back: an entry, true only if the agent has called since and is not gone.
Online ==
    /\ told' = "online"
    /\ log' = Append(log, "online")
    /\ wrong' = (wrong \/ ~(calls > since /\ age /= "gone"))
    /\ UNCHANGED <<since, untold>>

\* The plane's look: what it read disagrees with what the team was told.
Look(p) ==
    /\ pc[p] = "read"
    /\ ~Failing(p)
    /\ Wants(p) /= "none"
    /\ IF Wants(p) = "offline"
          THEN IF MakesOffline THEN Offline(calls, age /= "recent") ELSE UNCHANGED <<told, since, log, wrong, untold>>
          ELSE IF MakesOnline THEN Online ELSE UNCHANGED <<told, since, log, wrong, untold>>
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<age, calls, router, moved, seen, took>>

\* Nothing to do this time.
Pass(p) ==
    /\ pc[p] = "read"
    /\ ~Failing(p)
    /\ Wants(p) = "none"
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<age, calls, router, told, since, log, wrong, moved, untold, seen, took>>

\* The failover pass: the apps start elsewhere by the store's compare-and-set, judged against the last call as the
\* store holds it (ServerFailover.tla), unless another plane's took first.
Fail(p) ==
    /\ pc[p] = "read"
    /\ Failing(p)
    /\ IF age /= "recent" /\ ~moved
          THEN /\ moved' = TRUE
               /\ untold' = (told = "online")
               /\ took' = [took EXCEPT ![p] = TRUE]
          ELSE UNCHANGED <<moved, untold, took>>
    /\ pc' = [pc EXCEPT ![p] = "failed"]
    /\ UNCHANGED <<age, calls, router, told, since, log, wrong, seen>>

\* After its pass, a failover whose move took asks the store to tell the team the server went offline after the call
\* it judged the failure by. The entry is true: the apps were moved because the agent was quiet then.
FailTell(p) ==
    /\ pc[p] = "failed"
    /\ IF took[p] /\ MakesFailed
          THEN Offline(seen[p].calls, moved)
          ELSE UNCHANGED <<told, since, log, wrong, untold>>
    /\ took' = [took EXCEPT ![p] = FALSE]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<age, calls, router, moved, seen>>

Next ==
    \/ Tick
    \/ Call
    \/ \E p \in Planes : Read(p) \/ Look(p) \/ Pass(p) \/ Fail(p) \/ FailTell(p)

\* The planes keep looking; time and the agent are left free, so a server may stay quiet for ever.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes :
        WF_vars(Read(p)) /\ WF_vars(Look(p)) /\ WF_vars(Pass(p)) /\ WF_vars(Fail(p)) /\ WF_vars(FailTell(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ age \in {"recent", "quiet", "gone"}
    /\ calls \in 0..Calls
    /\ router \in BOOLEAN
    /\ told \in {"online", "offline"}
    /\ since \in 0..Calls
    /\ log \in Seq({"online", "offline"})
    /\ wrong \in BOOLEAN
    /\ moved \in BOOLEAN
    /\ untold \in BOOLEAN
    /\ took \in [Planes -> BOOLEAN]
    /\ pc \in [Planes -> {"idle", "read", "failed"}]

\* The team is told once each time: offline, then back online, then offline, never the same twice in a row.
OnceEach ==
    /\ Len(log) > 0 => log[1] = "offline"
    /\ \A i \in 1..(Len(log) - 1) : log[i] /= log[i + 1]

\* No entry says a server went offline while its agent was calling (or, for a failover's, when nothing failed over),
\* nor that it is back before it called again.
NeverWrong == ~wrong

\* Once the agent keeps calling, or stays gone, the team is told so in the end.
ToldInTheEnd ==
    /\ (<>[](age = "recent")) => <>[](told = "online")
    /\ (<>[](age = "gone")) => <>[](told = "offline")

\* A server whose apps a failover started elsewhere is told offline, however soon its agent calls again: the team
\* hears it went offline, and then that it is back.
FailureTold == untold ~> ~untold
=============================================================================
