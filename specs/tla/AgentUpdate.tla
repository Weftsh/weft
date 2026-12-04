----------------------------- MODULE AgentUpdate -----------------------------
(***************************************************************************)
(* A staged agent update (decision 0069, crates/domain/src/rollout.rs): a  *)
(* release reaches the canary stage, then the early stage, then every      *)
(* server. Control planes keep the rollout in one record, each working     *)
(* from what it last read of it and writing it back by compare-and-set. A  *)
(* server is told to take the release in the answer to its claim, once the *)
(* record says it took it, and acts on the answer later. Each server that  *)
(* took it reports in its next claim: on the new version, healthy if it   *)
(* passed the agent's own checks; on its old one again (a bad release that *)
(* does not start is put back by the script before each start), not. A    *)
(* bad release is one that fails those checks or does not start, chosen   *)
(* at the start; both cases are explored. A server may vanish, and         *)
(* one that took the release and is never heard from again counts as      *)
(* unhealthy. One unhealthy report halts the rollout, as does the kill     *)
(* switch; servers that took it are then told to go back.                 *)
(*                                                                         *)
(* A stage advances once every server it reaches that still calls in has  *)
(* taken the release and every server that took it is healthy.            *)
(*                                                                         *)
(* Naive = TRUE: a stage advances once its servers have the release,       *)
(* without waiting for their health reports.                               *)
(* Eager = TRUE: a stage advances once every server that took the release  *)
(* is healthy, without waiting for the servers it reaches to take it (the *)
(* previous version, which passed the early stage untried).               *)
(* NoCas = TRUE: a control plane writes back what it read, changed, even   *)
(* if another wrote the record since.                                      *)
(* AnswerFirst = TRUE: a server is told to take the release whether or not *)
(* writing that it took it succeeds.                                       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Agents,
    Planes,     \* the control planes that hear agents
    Cohort,     \* Cohort[a]: the first stage (1, 2 or 3) that reaches agent a
    MayVanish,  \* the agents that may stop calling in for good
    Naive,
    Eager,
    NoCas,
    AnswerFirst

\* The canary always reaches at least one server (rollout.rs: every stage reaches one at least).
ASSUME \E a \in Agents : Cohort[a] = 1

VARIABLES
    bad,        \* the release is broken: it does not start
    rec,        \* the rollout as stored: [stage, halted, taken, health]
    snap,       \* snap[c]: what control plane c last read of it
    version,    \* version[a]: "old" or "new"
    previous,   \* previous[a]: the version a ran before the release, or "none" if it never took it
    inbox,      \* inbox[a]: the answer on its way to a: "none", "take" or "back"
    gone        \* gone[a]: a has stopped calling in for good

vars == <<bad, rec, snap, version, previous, inbox, gone>>

Health == {"none", "pending", "healthy", "unhealthy"}
Record == [stage : 1..3, halted : BOOLEAN, taken : SUBSET Agents, health : [Agents -> Health]]

Init ==
    /\ bad \in BOOLEAN
    /\ rec = [stage |-> 1, halted |-> FALSE, taken |-> {}, health |-> [a \in Agents |-> "none"]]
    /\ snap = [c \in Planes |-> rec]
    /\ version = [a \in Agents |-> "old"]
    /\ previous = [a \in Agents |-> "none"]
    /\ inbox = [a \in Agents |-> "none"]
    /\ gone = [a \in Agents |-> FALSE]

\* Control plane c writes `new`: by compare-and-set, only if the record is still what c read.
Write(c, new) ==
    /\ NoCas \/ rec = snap[c]
    /\ rec' = new
    /\ snap' = [snap EXCEPT ![c] = new]

Read(c) ==
    /\ snap[c] # rec
    /\ snap' = [snap EXCEPT ![c] = rec]
    /\ UNCHANGED <<bad, rec, version, previous, inbox, gone>>

\* a claims, and the stage reaches it: c records that it took the release, then answers "take".
Offer(c, a) ==
    LET s == snap[c] IN
    /\ ~gone[a]
    /\ ~s.halted
    /\ Cohort[a] <= s.stage
    /\ a \notin s.taken
    /\ version[a] = "old"
    /\ inbox[a] = "none"
    /\ LET took == [s EXCEPT !.taken = @ \cup {a}, !.health[a] = "pending"] IN
       IF AnswerFirst /\ ~(NoCas \/ rec = snap[c])
       THEN UNCHANGED <<rec, snap>>
       ELSE Write(c, took)
    /\ inbox' = [inbox EXCEPT ![a] = "take"]
    /\ UNCHANGED <<bad, version, previous, gone>>

\* a claims again after taking it: on the new version, healthy if the release passed its checks; on the old
\* one, unhealthy.
Report(c, a) ==
    LET s == snap[c]
        healthy == version[a] = "new" /\ ~bad
    IN
    /\ ~gone[a]
    /\ a \in s.taken
    /\ s.health[a] = "pending"
    /\ inbox[a] = "none"
    /\ previous[a] = "old"
    /\ Write(c, [s EXCEPT !.health[a] = IF healthy THEN "healthy" ELSE "unhealthy",
                          !.halted = @ \/ ~healthy])
    /\ UNCHANGED <<bad, version, previous, inbox, gone>>

\* a took it and has not called in for ten minutes: unhealthy.
TimeOut(c, a) ==
    LET s == snap[c] IN
    /\ gone[a]
    /\ a \in s.taken
    /\ s.health[a] = "pending"
    /\ Write(c, [s EXCEPT !.health[a] = "unhealthy", !.halted = TRUE])
    /\ UNCHANGED <<bad, version, previous, inbox, gone>>

\* The servers stage s reaches that still call in: what a control plane counts from the servers it hears.
Reached(s) == {a \in Agents : Cohort[a] <= s.stage /\ ~gone[a]}

Advance(c) ==
    LET s == snap[c] IN
    /\ ~s.halted
    /\ s.stage < 3
    /\ s.taken # {}
    /\ Eager \/ Reached(s) \subseteq s.taken
    /\ Naive \/ \A a \in s.taken : s.health[a] = "healthy"
    /\ Write(c, [s EXCEPT !.stage = @ + 1])
    /\ UNCHANGED <<bad, version, previous, inbox, gone>>

Kill(c) ==
    LET s == snap[c] IN
    /\ ~s.halted
    /\ Write(c, [s EXCEPT !.halted = TRUE])
    /\ UNCHANGED <<bad, version, previous, inbox, gone>>

\* a claims on the new version while the rollout is halted: it is told to go back.
TellBack(a) ==
    /\ ~gone[a]
    /\ rec.halted
    /\ a \in rec.taken
    /\ version[a] = "new"
    /\ inbox[a] = "none"
    /\ inbox' = [inbox EXCEPT ![a] = "back"]
    /\ UNCHANGED <<bad, rec, snap, version, previous, gone>>

Take(a) ==
    /\ ~gone[a]
    /\ inbox[a] = "take"
    /\ version' = [version EXCEPT ![a] = "new"]
    /\ previous' = [previous EXCEPT ![a] = "old"]
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ UNCHANGED <<bad, rec, snap, gone>>

GoBack(a) ==
    /\ ~gone[a]
    /\ inbox[a] = "back"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ UNCHANGED <<bad, rec, snap, previous, gone>>

\* A bad release does not start: after three starts the script before each start puts the old one back.
Fail(a) ==
    /\ ~gone[a]
    /\ bad
    /\ version[a] = "new"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ UNCHANGED <<bad, rec, snap, previous, inbox, gone>>

Vanish(a) ==
    /\ a \in MayVanish
    /\ ~gone[a]
    /\ gone' = [gone EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<bad, rec, snap, version, previous, inbox>>

Here == {a \in Agents : ~gone[a]}
Finished ==
    /\ \A a \in Agents : inbox[a] = "none" \/ gone[a]
    /\ \/ rec.halted /\ \A a \in Here : version[a] = "old"
       \/ ~rec.halted /\ rec.stage = 3 /\ \A a \in Here : rec.health[a] = "healthy"
Rest == Finished /\ UNCHANGED vars

Next ==
    \/ \E c \in Planes : Read(c) \/ Advance(c) \/ Kill(c)
    \/ \E c \in Planes, a \in Agents : Offer(c, a) \/ Report(c, a) \/ TimeOut(c, a)
    \/ \E a \in Agents : TellBack(a) \/ Take(a) \/ GoBack(a) \/ Fail(a) \/ Vanish(a)
    \/ Rest

\* Kill is left out of fairness: nobody has to press it.
Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A c \in Planes : WF_vars(Read(c)) /\ WF_vars(Advance(c))
    /\ \A c \in Planes, a \in Agents : WF_vars(Offer(c, a)) /\ WF_vars(Report(c, a)) /\ WF_vars(TimeOut(c, a))
    /\ \A a \in Agents : WF_vars(TellBack(a)) /\ WF_vars(Take(a)) /\ WF_vars(GoBack(a)) /\ WF_vars(Fail(a))

-----------------------------------------------------------------------------
TypeOK ==
    /\ bad \in BOOLEAN
    /\ rec \in Record
    /\ snap \in [Planes -> Record]
    /\ version \in [Agents -> {"old", "new"}]
    /\ previous \in [Agents -> {"none", "old"}]
    /\ inbox \in [Agents -> {"none", "take", "back"}]
    /\ gone \in [Agents -> BOOLEAN]

\* A bad release never passes its current rollout stage: it never leaves the canary.
BadNeverPassesCanary == bad => rec.stage = 1

\* No stage is passed before every server it reached that still calls in has taken the release.
NoStageSkipped == \A a \in Agents : (Cohort[a] < rec.stage /\ ~gone[a]) => a \in rec.taken

\* Every server running the release can return to the version it ran before.
CanAlwaysGoBack == \A a \in Agents : version[a] = "new" => previous[a] = "old"

\* The kill switch halts every stage, and stays pressed: once halted, the rollout stays halted, no stage
\* advances, and no server is told to take the release.
HaltStopsEverything ==
    [][rec.halted => (rec'.halted /\ rec'.stage = rec.stage /\ rec'.taken = rec.taken)]_vars

\* A halted rollout ends with every server still calling in back on its previous version, including one
\* whose answer to take it was already on its way.
HaltedRollsBack == rec.halted ~> \A a \in Agents : gone[a] \/ version[a] = "old"

\* A good release that nobody halts reaches every server still calling in.
GoodReleaseReachesAll == <>(rec.halted \/ \A a \in Agents : gone[a] \/ version[a] = "new")
=============================================================================
