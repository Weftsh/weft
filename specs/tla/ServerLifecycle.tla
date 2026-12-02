-------------------------- MODULE ServerLifecycle --------------------------
(***************************************************************************)
(* A server Weft makes in a customer's cloud account, from the reservation *)
(* that keeps the account under its limit to the machine's removal         *)
(* (decision 0038; crates/application/src/clouds.rs, autoscaling.rs,       *)
(* crates/domain/src/server_phase.rs).                                     *)
(*                                                                         *)
(* Control-plane instances reserve a slot (a compare-and-set against the   *)
(* limit), ask the provider for a machine, and record its id. The          *)
(* provider's answer may be lost (a timeout after the machine was made, or *)
(* before), and a control plane may crash between any two steps. A         *)
(* machine's first boot installs the agent, or fails and never calls in.   *)
(* Servers that called in are placed on, drained, retired when empty and   *)
(* destroyed. Every pass of the autoscaler lists the provider's machines   *)
(* (by tag and name) to settle reservations whose answer never came, and   *)
(* gives up on a server whose agent has not called in by its boot deadline:*)
(* a tombstone record, retired, is written only if no record exists, so an *)
(* agent calling in at the same moment either wins (and the server stays)  *)
(* or finds itself retired (and is never placed on).                       *)
(*                                                                         *)
(* Variant "forget" frees the reservation when the provider's answer is    *)
(* lost. "nodeadline" never gives up on a server that does not call in.    *)
(* "unfenced" gives up on one without the tombstone. "noreconcile" never   *)
(* lists the provider's machines.                                          *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Ids,        \* server ids the control planes may hand out (random: never reused)
    Planes,     \* control-plane instances
    Max,        \* the account's limit
    MaxCrashes, \* control-plane crashes in one behaviour, at most
    Variant     \* "safe", "forget", "nodeadline", "unfenced" or "noreconcile"

VARIABLES
    row,        \* row[s]: the control plane's record of s: "none", "reserved" (no machine id) or "made"
    machine,    \* machine[s]: at the provider: "none", "running" or "gone"
    boots,      \* boots[s]: whether s's first boot installs the agent
    record,     \* record[s]: the server record: "none", "active", "draining" or "retired"
    called,     \* called[s]: s's agent has called in
    apps,       \* apps[s]: an app is placed on s
    late,       \* late[s]: s's boot deadline passed before its agent called in
    pc,         \* pc[p]: what plane p is part-way through, and on which server
    crashes     \* crashes so far

vars == <<row, machine, boots, record, called, apps, late, pc, crashes>>

Free == [op |-> "idle", s |-> "none"]
At(op, s) == [op |-> op, s |-> s]
Ops == {"idle", "create", "record", "release", "destroy", "forget"}

\* The phases a server goes through, as `weft servers list` shows them, and every step between two of them.
States == {"none", "reserved", "booting", "active", "draining", "retired", "gone"}

\* BEGIN TRANSITIONS
Transitions == {
    <<"none", "reserve", "reserved">>,
    <<"reserved", "created", "booting">>,
    <<"reserved", "created_called_in", "active">>,
    <<"reserved", "rejected", "none">>,
    <<"reserved", "found", "booting">>,
    <<"reserved", "found_called_in", "active">>,
    <<"reserved", "not_found", "none">>,
    <<"booting", "called_in", "active">>,
    <<"booting", "lost", "retired">>,
    <<"active", "drain", "draining">>,
    <<"draining", "undrain", "active">>,
    <<"draining", "emptied", "retired">>,
    <<"retired", "destroyed", "gone">>
}
\* END TRANSITIONS

Phase(s) ==
    IF row[s] = "reserved" THEN "reserved"
    ELSE IF row[s] = "made" THEN (IF record[s] = "none" THEN "booting" ELSE record[s])
    ELSE IF machine[s] = "gone" THEN "gone"
    ELSE "none"

TypeOK ==
    /\ row \in [Ids -> {"none", "reserved", "made"}]
    /\ machine \in [Ids -> {"none", "running", "gone"}]
    /\ boots \in [Ids -> BOOLEAN]
    /\ record \in [Ids -> {"none", "active", "draining", "retired"}]
    /\ called \in [Ids -> BOOLEAN]
    /\ apps \in [Ids -> BOOLEAN]
    /\ late \in [Ids -> BOOLEAN]
    /\ pc \in [Planes -> [op : Ops, s : Ids \cup {"none"}]]
    /\ crashes \in 0..MaxCrashes

Init ==
    /\ row = [s \in Ids |-> "none"]
    /\ machine = [s \in Ids |-> "none"]
    /\ boots = [s \in Ids |-> FALSE]
    /\ record = [s \in Ids |-> "none"]
    /\ called = [s \in Ids |-> FALSE]
    /\ apps = [s \in Ids |-> FALSE]
    /\ late = [s \in Ids |-> FALSE]
    /\ pc = [p \in Planes |-> Free]
    /\ crashes = 0

\* No plane is part-way through making s: in the code, the reservation is older than a create call may take.
Settled(s) == \A q \in Planes : ~(pc[q].s = s /\ pc[q].op \in {"create", "record", "release"})

(* ---- Making a server ---- *)

\* CloudStore::reserve: a compare-and-set against the account's limit, before the provider is asked.
Reserve(p, s) ==
    /\ pc[p] = Free
    /\ row[s] = "none" /\ machine[s] = "none" /\ record[s] = "none"
    /\ Cardinality({t \in Ids : row[t] # "none"}) < Max
    /\ row' = [row EXCEPT ![s] = "reserved"]
    /\ pc' = [pc EXCEPT ![p] = At("create", s)]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes>>

\* The provider is asked. It makes the machine and says so; refuses (a bad region, its own limit); or the answer
\* is lost (a timeout), with the machine made or not.
Create(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "create"
    /\ \/ /\ machine' = [machine EXCEPT ![s] = "running"]
          /\ \E b \in BOOLEAN : boots' = [boots EXCEPT ![s] = b]
          /\ pc' = [pc EXCEPT ![p] = At("record", s)]
       \/ /\ pc' = [pc EXCEPT ![p] = At("release", s)]
          /\ UNCHANGED <<machine, boots>>
       \/ /\ \E m \in {"none", "running"}, b \in BOOLEAN :
                /\ machine' = [machine EXCEPT ![s] = m]
                /\ boots' = [boots EXCEPT ![s] = b]
          \* The safe code keeps the reservation for the next pass to settle; "forget" frees it.
          /\ pc' = [pc EXCEPT ![p] = IF Variant = "forget" THEN At("release", s) ELSE Free]
    /\ UNCHANGED <<row, record, called, apps, late, crashes>>

\* CloudStore::created: the machine's id is recorded.
Record(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "record"
    /\ row' = [row EXCEPT ![s] = "made"]
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes>>

\* CloudStore::forget, for a reservation the provider refused.
Release(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "release"
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes>>

(* ---- The machine, its agent and its apps ---- *)

\* The first boot installed the agent, which calls in. An agent's call never changes a server's standing: a
\* server already given up on stays retired.
CallIn(s) ==
    /\ machine[s] = "running" /\ boots[s] /\ ~called[s]
    /\ called' = [called EXCEPT ![s] = TRUE]
    /\ record' = [record EXCEPT ![s] = IF record[s] = "none" THEN "active" ELSE record[s]]
    /\ UNCHANGED <<row, machine, boots, apps, late, pc, crashes>>

\* Placement puts an app only on an active server that called in (ServerStore::place, a compare-and-set).
Place(s) ==
    /\ called[s] /\ record[s] = "active" /\ machine[s] = "running" /\ ~apps[s]
    /\ apps' = [apps EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<row, machine, boots, record, called, late, pc, crashes>>

\* The app goes (deleted, or moved off a draining server).
Leave(s) ==
    /\ apps[s]
    /\ apps' = [apps EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<row, machine, boots, record, called, late, pc, crashes>>

\* The boot deadline passes with no call from the agent.
Late(s) ==
    /\ Variant # "nodeadline"
    /\ machine[s] = "running" /\ ~called[s] /\ ~late[s]
    /\ late' = [late EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<row, machine, boots, record, called, apps, pc, crashes>>

(* ---- The autoscaler's passes ---- *)

\* Every pass lists the provider's machines by tag. A reservation whose machine is there becomes the server it
\* is; one whose machine is not there, once no create can still be on its way, is freed. A tagged machine with
\* no reservation is left alone: another Weft may share the account, and its servers are not ours to remove.
Found(p, s) ==
    /\ Variant # "noreconcile"
    /\ pc[p] = Free /\ Settled(s)
    /\ row[s] = "reserved" /\ machine[s] = "running"
    /\ row' = [row EXCEPT ![s] = "made"]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, pc, crashes>>

NotFound(p, s) ==
    /\ Variant # "noreconcile"
    /\ pc[p] = Free /\ Settled(s)
    /\ row[s] = "reserved" /\ machine[s] = "none"
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, pc, crashes>>

\* ServerStore::stand, compare-and-sets.
Drain(p, s) ==
    /\ pc[p] = Free /\ row[s] = "made" /\ record[s] = "active"
    /\ record' = [record EXCEPT ![s] = "draining"]
    /\ UNCHANGED <<row, machine, boots, called, apps, late, pc, crashes>>

Undrain(p, s) ==
    /\ pc[p] = Free /\ record[s] = "draining"
    /\ record' = [record EXCEPT ![s] = "active"]
    /\ UNCHANGED <<row, machine, boots, called, apps, late, pc, crashes>>

\* ServerStore::retire: a draining server with no app on it.
Retire(p, s) ==
    /\ pc[p] = Free /\ record[s] = "draining" /\ ~apps[s]
    /\ record' = [record EXCEPT ![s] = "retired"]
    /\ UNCHANGED <<row, machine, boots, called, apps, late, pc, crashes>>

\* Giving up on a server whose agent never called in: a tombstone record, retired, written only if there is no
\* record (ServerStore::bury). "unfenced" goes straight to destroying it, from what it read.
Lost(p, s) ==
    /\ pc[p] = Free /\ row[s] = "made" /\ late[s] /\ ~called[s]
    /\ IF Variant = "unfenced"
         THEN /\ pc' = [pc EXCEPT ![p] = At("destroy", s)]
              /\ UNCHANGED record
         ELSE /\ record[s] = "none"
              /\ record' = [record EXCEPT ![s] = "retired"]
              /\ UNCHANGED pc
    /\ UNCHANGED <<row, machine, boots, called, apps, late, crashes>>

\* A retired server Weft made is destroyed, then forgotten.
StartDestroy(p, s) ==
    /\ pc[p] = Free /\ row[s] = "made" /\ record[s] = "retired" /\ machine[s] = "running"
    /\ pc' = [pc EXCEPT ![p] = At("destroy", s)]
    /\ UNCHANGED <<row, machine, boots, record, called, apps, late, crashes>>

\* The provider removes it; one already gone counts as removed.
Destroy(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "destroy"
    /\ machine' = [machine EXCEPT ![s] = "gone"]
    /\ pc' = [pc EXCEPT ![p] = At("forget", s)]
    /\ UNCHANGED <<row, boots, record, called, apps, late, crashes>>

Forget(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "forget"
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes>>

\* A control plane stops between two steps, and starts again knowing only what the stores hold.
Crash(p) ==
    /\ pc[p] # Free /\ crashes < MaxCrashes
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<row, machine, boots, record, called, apps, late>>

Next ==
    \/ \E p \in Planes :
        \/ Create(p) \/ Record(p) \/ Release(p) \/ Destroy(p) \/ Forget(p) \/ Crash(p)
        \/ \E s \in Ids :
            \/ Reserve(p, s) \/ Found(p, s) \/ NotFound(p, s) \/ Drain(p, s) \/ Undrain(p, s)
            \/ Retire(p, s) \/ Lost(p, s) \/ StartDestroy(p, s)
    \/ \E s \in Ids : CallIn(s) \/ Place(s) \/ Leave(s) \/ Late(s)

\* What the control planes and the provider always get round to; the customer's apps and people do as they like.
Fairness ==
    /\ \A p \in Planes :
        /\ WF_vars(Create(p)) /\ WF_vars(Record(p)) /\ WF_vars(Release(p))
        /\ WF_vars(Destroy(p)) /\ WF_vars(Forget(p))
    /\ WF_vars(\E p \in Planes, s \in Ids : Found(p, s) \/ NotFound(p, s) \/ Lost(p, s) \/ StartDestroy(p, s))
    /\ \A s \in Ids : WF_vars(Late(s)) /\ WF_vars(CallIn(s))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* The customer never pays for more machines than the limit they set.
NeverOverMax == Cardinality({s \in Ids : machine[s] = "running"}) <= Max

\* A machine is only removed with no app on it.
NoAppLost == \A s \in Ids : machine[s] = "gone" => ~apps[s]

\* Every server moves only along the transition table that `server_phase.rs` mirrors.
PhasesFollowTheTable ==
    [][\A s \in Ids : Phase(s) = Phase(s)' \/ \E e \in {t[2] : t \in Transitions} : <<Phase(s), e, Phase(s)'>> \in Transitions]_vars

\* Every running machine ends up known to the control plane (managed) or removed: none is billed in the dark.
EveryMachineManaged == \A s \in Ids : (machine[s] = "running") ~> (row[s] = "made" \/ machine[s] = "gone")

\* A machine whose agent never calls in is removed in the end: no dead server billed for ever, and none holding
\* the autoscaler in "a server is booting" for ever.
NoDeadServerForever == \A s \in Ids : (machine[s] = "running" /\ ~boots[s]) ~> (machine[s] = "gone")
=============================================================================
