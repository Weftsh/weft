-------------------------- MODULE AgentUpdateClaims --------------------------
(* What must never happen in a staged agent update, and what must in the    *)
(* end: `AgentUpdate` is what happens.                                      *)
EXTENDS AgentUpdate

TypeOK ==
    /\ fails \in SUBSET Agents
    /\ breaks \in SUBSET Agents
    /\ idle \in SUBSET Agents
    /\ rec \in Record
    /\ snap \in [Planes -> Record]
    /\ version \in [Agents -> {"old", "new"}]
    /\ previous \in [Agents -> {"none", "old"}]
    /\ inbox \in [Agents -> {"none", "take", "back"}]
    /\ gone \in [Agents -> BOOLEAN]
    /\ killed \in BOOLEAN
    /\ away \in {"never", "now", "were"}
    /\ unreached \in SUBSET Agents
    /\ soaked \in SUBSET Agents
    /\ quiet \in 0..2

\* A bad release, one that runs on no server, never passes its current rollout stage: it never leaves the canary.
BadNeverPassesCanary == fails = Agents => rec.stage = 1

\* Nor does one that runs and breaks the apps on every server, unless a server that took it stopped calling, or no control
\* plane could be reached, before it could say so.
BrokenNeverPassesCanary ==
    (/\ breaks = Agents
     /\ away = "never"
     /\ \A a \in rec.taken : gone[a] => rec.health[a] # "healthy") => rec.stage = 1

\* No stage is passed before as many servers run the release as it reaches, but for those of teams it is held back from;
\* and they are the ones it reaches, unless one of those never asks for work, or the control planes were not there to hear
\* it: others may take its place then.
NoStageSkipped ==
    [][rec'.stage # rec.stage =>
          /\ Cardinality({a \in rec.taken : Team[a] \notin HeldBack(rec)}) >= Cardinality(Reached(rec))
          /\ (idle = {} /\ away = "never") => Reached(rec) \subseteq rec.taken]_vars

\* A stage moves on only once every server it waited for has run the release for an hour.
EachStageLastsItsHour ==
    [][rec'.stage # rec.stage => \A a \in InHour(rec) : Team[a] \in HeldBack(rec)]_vars

\* No server beyond the stage takes the release while one that runs it is in its hour.
NobodyBeyondInTheHour ==
    [][\A a \in rec'.taken \ rec.taken : a \in Reached(rec) \/ InHour(rec) = {}]_vars

\* The rollout has not finished while a server that took the release before that is in its hour.
NotFinishedInTheHour == rec.finished => InHour(rec) \subseteq rec.late

\* Nor within an hour of the last stage's beginning, when most servers have only just been told.
LastStageLastsAnHour == [][rec'.finished # rec.finished => quiet = 2]_vars

\* The teams with a server that could say anything but "healthy": one the release does not run on, or breaks the apps of,
\* or that says so, or that does not call in.
Doubtful == {Team[a] : a \in fails \cup breaks \cup {b \in Agents : gone[b] /\ b \in MayVanish}}

\* One team's servers alone, whatever they say and whenever, never halt the rollout for another's, and never send
\* another's back.
OneTeamDecidesForItself ==
    (~killed /\ Cardinality(Doubtful) <= 1) =>
        /\ ~rec.halted
        /\ \A a \in Agents : inbox[a] = "back" => Team[a] \in Doubtful

\* A release that runs everywhere is never held against anyone's servers unless one of them is gone: the control planes
\* being away is nobody's fault but theirs.
AwayIsNobodysFault == (~killed /\ Doubtful = {}) => (~rec.halted /\ HeldBack(rec) = {})

\* Once the rollout has finished, only the kill switch halts it, and no team is held back from that was not before.
FinishedStays ==
    [][rec.finished => /\ rec'.finished
                       /\ HeldBack(rec') = HeldBack(rec)
                       /\ (rec'.halted = rec.halted \/ killed')]_vars

\* Every server running the release can return to the version it ran before.
CanAlwaysGoBack == \A a \in Agents : version[a] = "new" => previous[a] = "old"

\* The kill switch halts every stage, and stays pressed: once halted, the rollout stays halted, no stage
\* advances, and no server is told to take the release.
HaltStopsEverything ==
    [][rec.halted => (rec'.halted /\ rec'.stage = rec.stage /\ rec'.taken = rec.taken)]_vars

\* A halted rollout ends with every server still calling in back on its previous version, including one
\* whose answer to take it was already on its way.
HaltedRollsBack == rec.halted ~> \A a \in Agents : gone[a] \/ version[a] = "old"

\* Held back from a team, the release leaves all of its servers: with one team, that is every server there is.
HeldBackRollsBack ==
    (HeldBack(rec) # {}) ~> \A a \in Agents : Team[a] \in HeldBack(rec) => (gone[a] \/ version[a] = "old")

\* A server that took the release once the rollout had finished, and said that its apps are silent, goes back from it,
\* though it is held back from nobody.
LateGoesBack ==
    \A a \in Agents : (a \in rec.late /\ rec.health[a] = "silent") ~> (gone[a] \/ version[a] = "old")

\* Unless it is halted, the release reaches every server it runs on that asks for work, but for the teams it is held
\* back from and the servers that said it broke their apps: one that never asks keeps it from nobody else.
ReachesAllItRunsOn ==
    <>[](\/ rec.halted
         \/ \A a \in Agents :
               gone[a] \/ a \in idle \/ a \in fails \/ version[a] = "new" \/ Team[a] \in HeldBack(rec)
               \/ rec.health[a] = "silent")
=============================================================================
