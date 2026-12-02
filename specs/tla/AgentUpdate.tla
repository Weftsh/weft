----------------------------- MODULE AgentUpdate -----------------------------
(***************************************************************************)
(* A staged agent update (crates/domain/src/rollout.rs): a release reaches  *)
(* the canary stage, then the early stage, then every server; each updated  *)
(* server reports healthy or unhealthy; one unhealthy report halts the      *)
(* rollout, as does the kill switch; halted servers return to the version   *)
(* they ran before. Whether the release is bad is chosen at the start, and *)
(* both cases are explored.                                                 *)
(*                                                                         *)
(* Naive = TRUE: a stage advances once its servers have the release,       *)
(* without waiting for their health reports.                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Agents,
    Cohort,     \* Cohort[a]: the first stage (1, 2 or 3) that reaches agent a
    Naive

VARIABLES
    bad,        \* the release is broken: every server that runs it reports unhealthy
    stage,      \* 1 canary, 2 early, 3 all
    halted,
    version,    \* version[a]: "old" or "new"
    previous,   \* previous[a]: the version a ran before the release, or "none" if it never took it
    health      \* health[a]: "none", "pending", "healthy" or "unhealthy"

vars == <<bad, stage, halted, version, previous, health>>

Updated == {a \in Agents : previous[a] # "none"}

Init ==
    /\ bad \in BOOLEAN
    /\ stage = 1
    /\ halted = FALSE
    /\ version = [a \in Agents |-> "old"]
    /\ previous = [a \in Agents |-> "none"]
    /\ health = [a \in Agents |-> "none"]

Update(a) ==
    /\ ~halted
    /\ Cohort[a] <= stage
    /\ previous[a] = "none"
    /\ version' = [version EXCEPT ![a] = "new"]
    /\ previous' = [previous EXCEPT ![a] = "old"]
    /\ health' = [health EXCEPT ![a] = "pending"]
    /\ UNCHANGED <<bad, stage, halted>>

Report(a) ==
    /\ version[a] = "new"
    /\ health[a] = "pending"
    /\ health' = [health EXCEPT ![a] = IF bad THEN "unhealthy" ELSE "healthy"]
    /\ halted' = (halted \/ bad)
    /\ UNCHANGED <<bad, stage, version, previous>>

Advance ==
    /\ ~halted
    /\ stage < 3
    /\ Updated # {}
    /\ Naive \/ \A a \in Updated : health[a] = "healthy"
    /\ stage' = stage + 1
    /\ UNCHANGED <<bad, halted, version, previous, health>>

Kill ==
    /\ ~halted
    /\ halted' = TRUE
    /\ UNCHANGED <<bad, stage, version, previous, health>>

Rollback(a) ==
    /\ halted
    /\ version[a] = "new"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ UNCHANGED <<bad, stage, halted, previous, health>>

Finished ==
    \/ halted /\ \A a \in Agents : version[a] = "old"
    \/ ~halted /\ stage = 3 /\ \A a \in Agents : health[a] = "healthy"
Rest == Finished /\ UNCHANGED vars

Next ==
    \/ \E a \in Agents : Update(a) \/ Report(a) \/ Rollback(a)
    \/ Advance \/ Kill \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A a \in Agents : WF_vars(Update(a)) /\ WF_vars(Report(a)) /\ WF_vars(Rollback(a))
    /\ WF_vars(Advance)

-----------------------------------------------------------------------------
TypeOK ==
    /\ bad \in BOOLEAN
    /\ stage \in 1..3
    /\ halted \in BOOLEAN
    /\ version \in [Agents -> {"old", "new"}]
    /\ previous \in [Agents -> {"none", "old"}]
    /\ health \in [Agents -> {"none", "pending", "healthy", "unhealthy"}]

\* A bad release never passes its current rollout stage: it never leaves the canary.
BadNeverPassesCanary == bad => stage = 1

\* Every server running the release can return to the version it ran before.
CanAlwaysGoBack == \A a \in Agents : version[a] = "new" => previous[a] = "old"

\* The kill switch halts every stage: once halted, no stage advances and no server takes the release.
HaltStopsEverything ==
    [][halted => (stage' = stage /\ \A a \in Agents : version[a] = "old" => version'[a] = "old")]_vars

\* A halted rollout ends with every server back on its previous version.
HaltedRollsBack == halted ~> \A a \in Agents : version[a] = "old"

\* A good release that nobody halts reaches every server.
GoodReleaseReachesAll == <>(halted \/ \A a \in Agents : version[a] = "new")
=============================================================================
