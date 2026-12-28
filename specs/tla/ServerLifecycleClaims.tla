----------------------- MODULE ServerLifecycleClaims -----------------------
(***************************************************************************)
(* What must hold of a server Weft makes in a cloud account, whose life    *)
(* ServerLifecycle steps through.                                          *)
(***************************************************************************)
EXTENDS ServerLifecycle

TypeOK ==
    /\ row \in [Ids -> {"none", "reserved", "made"}]
    /\ machine \in [Ids -> {"none", "running", "gone"}]
    /\ record \in [Ids -> {"none", "active", "draining", "retired"}]
    /\ {boots, called, apps, late, before} \subseteq [Ids -> BOOLEAN]
    /\ pc \in [Planes -> [op : Ops, s : Ids \cup {"none"}, t : Teams \cup {"none"}]]
    /\ crashes \in 0..MaxCrashes
    /\ mode \in [Accounts -> Modes]
    /\ checked \in [Accounts -> [on : BOOLEAN, saw : SUBSET Ids]]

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
