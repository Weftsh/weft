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
(* or finds itself retired (and is never placed on). A person removing a   *)
(* server goes the same way: its reservation is settled first, and one     *)
(* whose agent has not called in gets the same tombstone, at any time.     *)
(* The account's owner may delete a machine at the provider at any time:   *)
(* no list shows it then and its agent goes quiet, its reservation settled *)
(* or not and apps placed on it or not. A person may connect another       *)
(* account in its place (decision 0171), which shows no machine made with  *)
(* the token before: refused while one runs or a create may still make it. *)
(*                                                                         *)
(* Each team has accounts of its own, each with its own limit and its own  *)
(* mode (decisions 0021, 0025, 0041), and the autoscaler's pass for a team *)
(* lists each account's machines and acts with its token on that team's    *)
(* servers in it alone. It adds servers in one account, but settles and    *)
(* finishes what stands in every one, whatever its mode; only where the    *)
(* mode is on does it give up on a server by itself.                       *)
(*                                                                         *)
(* Variant "forget" frees the reservation when the provider's answer is    *)
(* lost. "nodeadline" never gives up on a server that does not call in.    *)
(* "unfenced" gives up on one without the tombstone. "noreconcile" never   *)
(* lists the provider's machines. "crossteam" settles and destroys every   *)
(* team's servers against the one account its pass lists. "oneaccount"     *)
(* looks only at the account it adds servers in: the team's first whose    *)
(* mode is not off. "anymode" gives up on servers in a dry run too.        *)
(* "byhand" is a person's removal as it was: from what it read, a server   *)
(* with no record is destroyed with no tombstone, and a reservation with   *)
(* no machine id is asked away at the provider, which knows none by no     *)
(* name, and forgotten. "quiet" is a person's removal that forgets a       *)
(* reservation in no list by that alone, though its agent had called in    *)
(* and an app is placed on it. "kept" keeps such a reservation for its     *)
(* record, even once retired. "connects" takes a reservation that neither  *)
(* account shows for one never made while its create may still act.        *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Ids,        \* server ids the control planes may hand out (random: never reused)
    Planes,     \* control-plane instances
    Max,        \* the account's limit
    MaxCrashes, \* control-plane crashes in one behaviour, at most
    TeamOf,     \* TeamOf[s]: the team that reserves s, in whose account its machine is made
    AccountOf,  \* AccountOf[s]: that account, one of TeamOf[s]'s
    AccountsOf, \* AccountsOf[t]: team t's accounts, numbered in the order they are read
    Modes,      \* the modes a team may set an account to: "on", "dry-run" and "off", or fewer
    Variant     \* "safe", "forget", "nodeadline", "unfenced", "noreconcile", "crossteam", "oneaccount", "anymode",
                \* "byhand", "quiet", "kept" or "connects"

VARIABLES
    row,        \* row[s]: the control plane's record of s: "none", "reserved" (no machine id) or "made"
    machine,    \* machine[s]: at the provider: "none", "running" or "gone"
    boots,      \* boots[s]: whether s's first boot installs the agent
    record,     \* record[s]: the server record: "none", "active", "draining" or "retired"
    called,     \* called[s]: s's agent has called in
    apps,       \* apps[s]: an app is placed on s
    late,       \* late[s]: s's boot deadline passed before its agent called in
    pc,         \* pc[p]: what plane p is part-way through, on which server, and with which team's token
    crashes,    \* crashes so far
    mode,       \* mode[a]: how the autoscaler treats account a, as its team set it
    before      \* before[s]: s's machine stands, or may yet be made, in an account another has taken the place of

steps == <<row, machine, boots, record, called, apps, late, pc, crashes, before>>
vars == <<steps, mode>>

Teams == {TeamOf[s] : s \in Ids}
Free == [op |-> "idle", s |-> "none", t |-> "none"]
At(op, s, t) == [op |-> op, s |-> s, t |-> t]
Ops == {"idle", "create", "record", "release", "destroy", "forget"}

Accounts == UNION {AccountsOf[t] : t \in Teams}

\* The account team t's pass adds servers in: the first whose mode is not off.
Scaled(t, a) ==
    LET on == {b \in AccountsOf[t] : mode[b] # "off"}
    IN a \in on /\ \A b \in on : a <= b
\* The servers team t's pass acts on: its own, whichever account they are in; in "crossteam" every team's; in
\* "oneaccount" those of the account it adds servers in.
Mine(t, s) ==
    \/ Variant = "crossteam"
    \/ TeamOf[s] = t /\ (Variant = "oneaccount" => Scaled(t, AccountOf[s]))
\* What the provider lists in team t's account, the one that is connected now.
Listed(t, s) == machine[s] = "running" /\ TeamOf[s] = t /\ ~before[s]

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
    <<"reserved", "vanished", "gone">>,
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
    /\ record \in [Ids -> {"none", "active", "draining", "retired"}]
    /\ {boots, called, apps, late, before} \subseteq [Ids -> BOOLEAN]
    /\ pc \in [Planes -> [op : Ops, s : Ids \cup {"none"}, t : Teams \cup {"none"}]]
    /\ crashes \in 0..MaxCrashes
    /\ mode \in [Accounts -> Modes]

Init ==
    /\ mode \in [Accounts -> Modes]
    /\ row = [s \in Ids |-> "none"] /\ machine = row /\ record = row
    /\ boots = [s \in Ids |-> FALSE] /\ called = boots /\ apps = boots /\ late = boots /\ before = boots
    /\ pc = [p \in Planes |-> Free] /\ crashes = 0

\* No plane is part-way through making s: in the code, the reservation is older than a create call may take.
Settled(s) == \A q \in Planes : ~(pc[q].s = s /\ pc[q].op \in {"create", "record", "release"})

(* ---- Making a server ---- *)

\* CloudStore::reserve: a compare-and-set against the account's limit, before the provider is asked.
Reserve(p, s) ==
    /\ pc[p] = Free
    /\ row[s] = "none" /\ machine[s] = "none" /\ record[s] = "none"
    /\ Cardinality({u \in Ids : row[u] # "none" /\ AccountOf[u] = AccountOf[s]}) < Max
    /\ row' = [row EXCEPT ![s] = "reserved"]
    /\ pc' = [pc EXCEPT ![p] = At("create", s, TeamOf[s])]
    /\ before' = [before EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes>>

\* The provider is asked. It makes the machine and says so; refuses (a bad region, its own limit); or the answer
\* is lost (a timeout), with the machine made or not.
Create(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "create"
    /\ \/ /\ machine' = [machine EXCEPT ![s] = "running"]
          /\ \E b \in BOOLEAN : boots' = [boots EXCEPT ![s] = b]
          /\ pc' = [pc EXCEPT ![p] = At("record", s, pc[p].t)]
       \/ /\ pc' = [pc EXCEPT ![p] = At("release", s, pc[p].t)]
          /\ UNCHANGED <<machine, boots, before>>
       \/ /\ \E m \in {"none", "running"}, b \in BOOLEAN :
                /\ machine' = [machine EXCEPT ![s] = m]
                /\ boots' = [boots EXCEPT ![s] = b]
          \* The safe code keeps the reservation for the next pass to settle; "forget" frees it.
          /\ pc' = [pc EXCEPT ![p] = IF Variant = "forget" THEN At("release", s, pc[p].t) ELSE Free]
    /\ UNCHANGED <<row, record, called, apps, late, crashes, before>>

\* CloudStore::created: the machine's id is recorded.
Record(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "record"
    /\ row' = [row EXCEPT ![s] = "made"]
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes, before>>

\* CloudStore::forget, for a reservation the provider refused.
Release(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "release"
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes, before>>

(* ---- The machine, its agent and its apps ---- *)

\* The first boot installed the agent, which calls in. An agent's call never changes a server's standing: a
\* server already given up on stays retired.
CallIn(s) ==
    /\ machine[s] = "running" /\ boots[s] /\ ~called[s]
    /\ called' = [called EXCEPT ![s] = TRUE]
    /\ record' = [record EXCEPT ![s] = IF record[s] = "none" THEN "active" ELSE record[s]]
    /\ UNCHANGED <<row, machine, boots, apps, late, pc, crashes, before>>

\* Placement puts an app only on an active server that called in (ServerStore::place, a compare-and-set).
Place(s) ==
    /\ called[s] /\ record[s] = "active" /\ machine[s] = "running" /\ ~apps[s]
    /\ apps' = [apps EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<row, machine, boots, record, called, late, pc, crashes, before>>

\* The app goes (deleted, or moved off a draining server).
Leave(s) ==
    /\ apps[s]
    /\ apps' = [apps EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<row, machine, boots, record, called, late, pc, crashes, before>>

\* The account's owner deletes the machine at the provider, whatever runs on it. Its agent is quiet from then on, and
\* its apps are placed on it until they are moved (`Leave`; `ServerFailover.tla`).
Vanish(s) ==
    /\ machine[s] = "running"
    /\ machine' = [machine EXCEPT ![s] = "gone"]
    /\ UNCHANGED <<row, boots, record, called, apps, late, pc, crashes, before>>

\* The boot deadline passes with no call from the agent.
Late(s) ==
    /\ Variant # "nodeadline"
    /\ machine[s] # "none" /\ ~called[s] /\ ~late[s]
    /\ late' = [late EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<row, machine, boots, record, called, apps, pc, crashes, before>>

(* ---- The autoscaler's passes ---- *)

\* Every pass, for one team, lists the machines in that team's account by tag. A reservation whose machine is
\* there becomes the server it is; one whose machine is not there, once no create can still be on its way, is
\* freed. One whose agent called in was made, and an app may be placed on it: it is freed only once it is retired
\* (`kept_unlisted`). A tagged machine with no reservation is left alone: another Weft may share the account, and its
\* servers are not ours to remove.
Found(p, t, s) ==
    /\ Variant # "noreconcile"
    /\ pc[p] = Free /\ Settled(s) /\ Mine(t, s)
    /\ row[s] = "reserved" /\ Listed(t, s)
    /\ row' = [row EXCEPT ![s] = "made"]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, pc, crashes, before>>

NotFound(p, t, s) ==
    /\ Variant # "noreconcile"
    /\ pc[p] = Free /\ Settled(s) /\ Mine(t, s)
    /\ row[s] = "reserved" /\ ~Listed(t, s)
    /\ record[s] \in (IF Variant = "kept" THEN {"none"} ELSE {"none", "retired"})
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, pc, crashes, before>>

\* ServerStore::stand, compare-and-sets. A person's removal drains a reservation too, once it is settled that no list
\* has it and its agent is quiet (`retire_unlisted`).
Drain(p, s) ==
    /\ pc[p] = Free /\ record[s] = "active"
    /\ row[s] = "made" \/ (row[s] = "reserved" /\ Settled(s) /\ machine[s] = "gone")
    /\ record' = [record EXCEPT ![s] = "draining"]
    /\ UNCHANGED <<row, machine, boots, called, apps, late, pc, crashes, before>>

Undrain(p, s) ==
    /\ pc[p] = Free /\ record[s] = "draining"
    /\ record' = [record EXCEPT ![s] = "active"]
    /\ UNCHANGED <<row, machine, boots, called, apps, late, pc, crashes, before>>

\* ServerStore::retire: a draining server with no app on it.
Retire(p, s) ==
    /\ pc[p] = Free /\ record[s] = "draining" /\ ~apps[s]
    /\ record' = [record EXCEPT ![s] = "retired"]
    /\ UNCHANGED <<row, machine, boots, called, apps, late, pc, crashes, before>>

\* Giving up on a server whose agent never called in: a tombstone record, retired, written only if there is no
\* record (ServerStore::bury), and only where the account's mode lets Weft remove servers by itself: elsewhere it says
\* that the server is billed, and a person removes it. "unfenced" goes straight to destroying it, from what it read.
Lost(p, t, s) ==
    /\ pc[p] = Free /\ Mine(t, s) /\ row[s] = "made" /\ late[s] /\ ~called[s]
    /\ mode[AccountOf[s]] = "on" \/ Variant = "anymode"
    /\ IF Variant = "unfenced"
         THEN /\ pc' = [pc EXCEPT ![p] = At("destroy", s, t)]
              /\ UNCHANGED record
         ELSE /\ record[s] = "none"
              /\ record' = [record EXCEPT ![s] = "retired"]
              /\ UNCHANGED pc
    /\ UNCHANGED <<row, machine, boots, called, apps, late, crashes, before>>

\* A person removes a server whose agent has not called in, however lately it was made: the tombstone first, as
\* above, and `StartDestroy` after it. A reservation is settled first (`Found`, `NotFound`), and refused until it can
\* be; one that called in is drained and retired, and then destroyed or, in no list, freed. "byhand" went straight to destroying what it read: a reservation
\* has no machine id to destroy, so nothing is destroyed and its row is forgotten all the same.
RemoveByHand(p, s) ==
    /\ pc[p] = Free /\ row[s] # "none" /\ record[s] = "none"
    /\ IF Variant = "byhand"
         THEN /\ pc' = [pc EXCEPT ![p] = At(IF row[s] = "made" THEN "destroy" ELSE "forget", s, TeamOf[s])]
              /\ UNCHANGED record
         ELSE /\ row[s] = "made"
              /\ record' = [record EXCEPT ![s] = "retired"]
              /\ UNCHANGED pc
    /\ UNCHANGED <<row, machine, boots, called, apps, late, crashes, before>>

\* "quiet": a person removes a reservation in no list, whose agent called in and went quiet, and it is forgotten there
\* and then, as one never made is.
ForgetQuiet(p, s) ==
    /\ Variant = "quiet"
    /\ pc[p] = Free /\ Settled(s) /\ row[s] = "reserved" /\ machine[s] = "gone"
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, pc, crashes, before>>

\* A retired server Weft made is destroyed, with its team's token, then forgotten.
StartDestroy(p, t, s) ==
    /\ pc[p] = Free /\ Mine(t, s) /\ row[s] = "made" /\ record[s] = "retired"
    /\ pc' = [pc EXCEPT ![p] = At("destroy", s, t)]
    /\ UNCHANGED <<row, machine, boots, record, called, apps, late, crashes, before>>

\* The provider removes it from the account whose token asked; one not there counts as removed, as one already
\* gone must.
Destroy(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "destroy"
    /\ machine' = [machine EXCEPT ![s] = IF TeamOf[s] = pc[p].t /\ ~before[s] THEN "gone" ELSE machine[s]]
    /\ pc' = [pc EXCEPT ![p] = At("forget", s, pc[p].t)]
    /\ UNCHANGED <<row, boots, record, called, apps, late, crashes, before>>

Forget(p) ==
    LET s == pc[p].s IN
    /\ pc[p].op = "forget"
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ UNCHANGED <<machine, boots, record, called, apps, late, crashes, before>>

\* Another account takes the place of account a with no machine left behind (`Clouds::check_token`): neither token shows
\* one, and no create can still be on its way, which "connects" did not wait for.
Connects(a) ==
    /\ \A s \in Ids : AccountOf[s] = a /\ row[s] # "none" =>
        machine[s] # "running" /\ (Settled(s) \/ Variant = "connects")
    /\ before' = [s \in Ids |-> before[s] \/ (AccountOf[s] = a /\ (machine[s] = "running" \/ ~Settled(s)))]
    /\ UNCHANGED <<row, machine, boots, record, called, apps, late, pc, crashes>>

\* A control plane stops between two steps, and starts again knowing only what the stores hold.
Crash(p) ==
    /\ pc[p] # Free /\ crashes < MaxCrashes
    /\ pc' = [pc EXCEPT ![p] = Free]
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<row, machine, boots, record, called, apps, late, before>>

\* The mode is what the team set it to; what a pass does in each is what is modelled, not the setting of it.
Next ==
    /\ UNCHANGED mode
    /\ \/ \E p \in Planes :
           \/ Create(p) \/ Record(p) \/ Release(p) \/ Destroy(p) \/ Forget(p) \/ Crash(p)
           \/ \E s \in Ids :
               \/ Reserve(p, s) \/ Drain(p, s) \/ Undrain(p, s) \/ Retire(p, s) \/ RemoveByHand(p, s)
               \/ ForgetQuiet(p, s)
               \/ \E t \in Teams : Found(p, t, s) \/ NotFound(p, t, s) \/ Lost(p, t, s) \/ StartDestroy(p, t, s)
       \/ \E s \in Ids : CallIn(s) \/ Place(s) \/ Leave(s) \/ Late(s) \/ Vanish(s)
       \/ \E a \in Accounts : Connects(a)

\* What the control planes and the provider always get round to; the customer's apps and people do as they like.
Fairness ==
    /\ \A p \in Planes :
        /\ WF_steps(Create(p)) /\ WF_steps(Record(p)) /\ WF_steps(Release(p))
        /\ WF_steps(Destroy(p)) /\ WF_steps(Forget(p))
    \* Every pass looks at every server: one team's churn never keeps another's servers from being settled.
    /\ \A s \in Ids :
        WF_steps(\E p \in Planes, t \in Teams : Found(p, t, s) \/ NotFound(p, t, s) \/ Lost(p, t, s) \/ StartDestroy(p, t, s))
    /\ \A s \in Ids : WF_steps(Late(s)) /\ WF_steps(CallIn(s))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* No team pays for more machines in an account than the limit it set there.
NeverOverMax == \A a \in Accounts : Cardinality({s \in Ids : AccountOf[s] = a /\ machine[s] = "running"}) <= Max

\* A running machine is always one the control plane keeps a row for: it never forgets one still billed.
NoneForgottenRunning == \A s \in Ids : machine[s] = "running" => row[s] # "none"

\* Weft removes a machine only with no app on it.
NoAppLost == \A p \in Planes : pc[p].op = "destroy" => ~apps[pc[p].s]

\* A server is forgotten only with no app placed on it, and once nothing can be: one whose agent called in is retired.
NoneForgottenInUse == \A s \in Ids : row[s] = "none" => ~apps[s] /\ record[s] \in {"none", "retired"}

\* Every server moves only along the transition table that `server_phase.rs` mirrors.
PhasesFollowTheTable ==
    [][\A s \in Ids : Phase(s) = Phase(s)' \/ \E e \in {t[2] : t \in Transitions} : <<Phase(s), e, Phase(s)'>> \in Transitions]_vars

\* Every running machine ends up known to the control plane (managed) or removed: none is billed in the dark.
EveryMachineManaged == \A s \in Ids : (machine[s] = "running") ~> (row[s] = "made" \/ machine[s] = "gone")

\* A machine whose agent never calls in is removed in the end: no dead server billed for ever, and none holding
\* the autoscaler in "a server is booting" for ever.
NoDeadServerForever ==
    \A s \in Ids : (machine[s] = "running" /\ ~boots[s] /\ mode[AccountOf[s]] = "on") ~> (machine[s] = "gone")

\* A retired server gives its place under the limit back in the end, whichever account it is in, whatever that account's
\* mode is now and wherever its machine went: what was retired is destroyed first (`NoneForgottenRunning`).
EveryPlaceGivenBack == \A s \in Ids : record[s] = "retired" ~> row[s] = "none"

\* In an account in a dry run, or whose scaling is off, no pass gives up on a server.
OnlyPeopleGiveUp == [][\A p \in Planes, t \in Teams, s \in Ids : Lost(p, t, s) => mode[AccountOf[s]] = "on"]_vars
=============================================================================
