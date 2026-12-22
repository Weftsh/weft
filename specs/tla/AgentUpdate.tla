----------------------------- MODULE AgentUpdate -----------------------------
(***************************************************************************)
(* A staged agent update (decision 0069, crates/domain/src/rollout.rs): a  *)
(* release reaches the canary stage, then the early stage, then every      *)
(* server. Control planes keep the rollout in one record, each working     *)
(* from what it last read of it and writing it back by compare-and-set. A  *)
(* server is told to take the release in the answer to its claim, once the *)
(* record says it took it, and acts on the answer later. Each server that  *)
(* took it reports in its next claim: on the new version, healthy if it    *)
(* passed the agent's own checks; on its old one again (a release that     *)
(* does not start is put back by the script before each start), not. The   *)
(* servers it does not run on are chosen at the start: none for a good     *)
(* release, all for a bad one, and any in between, which stands as well    *)
(* for servers that say so untruly. A server may vanish, one that took the *)
(* release and is not heard again counting as unhealthy; be away at first  *)
(* and call in late; or never ask for work, so never take it.              *)
(*                                                                         *)
(* Servers are teams'. An unhealthy server holds the release back from its *)
(* own team: that team's servers go back and take it no more. Servers of   *)
(* two teams, and of a fair share of those that took it, halt the rollout  *)
(* for everyone, as does the kill switch. Once every stage is reached and  *)
(* nobody has taken the release for long, the rollout has finished: a      *)
(* server that takes it after that is alone if it fails.                   *)
(*                                                                         *)
(* The control planes may all be out of reach for a while. Nobody is       *)
(* answered then, so a server on trial goes back, saying so, which is not  *)
(* counted against the release: the server is offered it again. And ten    *)
(* minutes of silence are ten in which somebody was there to be called.    *)
(*                                                                         *)
(* A stage advances once every server it reaches that still calls in has  *)
(* taken the release and every server that took it is healthy, but for     *)
(* teams it is held back from, whose place the next servers take. It does  *)
(* not wait for a server that never asks (in the code, an hour at most).   *)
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
(* OneForAll = TRUE: one unhealthy server halts the rollout for every      *)
(* team's, whenever it took the release (the previous version).            *)
(* WaitsForAll = TRUE: a stage waits for a server it reaches as long as it *)
(* calls in, whether or not it ever takes the release (the previous one).  *)
(* BlamesServers = TRUE: what follows from the control planes being out of *)
(* reach is held against the server it happened to (the previous version). *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Agents,
    Planes,     \* the control planes that hear agents
    Cohort,     \* Cohort[a]: the first stage (1, 2 or 3) that reaches agent a
    Team,       \* Team[a]: whose server a is
    MayVanish,  \* the agents that may stop calling in for good
    MayFail,    \* the choices of servers the release does not run on
    MayBeLate,  \* the agents that may be away as the rollout starts, first reached by the last stage
    MayIdle,    \* the agents that may call in and never ask for work
    Naive,
    Eager,
    NoCas,
    AnswerFirst,
    OneForAll,
    WaitsForAll,
    MayBeAway,  \* whether the control planes may be out of every server's reach, once
    BlamesServers

\* The canary always reaches at least one server (rollout.rs: every stage reaches one at least).
ASSUME \E a \in Agents : Cohort[a] = 1

VARIABLES
    fails,      \* the servers the release does not run on, or that say so
    idle,       \* the servers that call in and never ask for work
    rec,        \* the rollout as stored: [stage, halted, finished, taken, late, health]
    snap,       \* snap[c]: what control plane c last read of it
    version,    \* version[a]: "old" or "new"
    previous,   \* previous[a]: the version a ran before the release, or "none" if it never took it
    inbox,      \* inbox[a]: the answer on its way to a: "none", "take" or "back"
    gone,       \* gone[a]: a does not call in: not yet, or no more
    killed,     \* the kill switch was pressed
    away,       \* the control planes are out of reach: "never" yet, "now", or they "were"
    unreached   \* the servers that went back because they could not reach them, and have not said so yet

vars == <<fails, idle, rec, snap, version, previous, inbox, gone, killed, away, unreached>>
chosen == <<fails, idle>>
absence == <<away, unreached>>

Health == {"none", "pending", "healthy", "unhealthy"}
Record == [stage : 1..3, halted : BOOLEAN, finished : BOOLEAN, taken : SUBSET Agents, late : SUBSET Agents,
           health : [Agents -> Health]]

Max(m, n) == IF m > n THEN m ELSE n
Min(S) == CHOOSE n \in S : \A m \in S : n <= m

\* The teams the release is held back from: a server of theirs took it before the rollout finished and was unhealthy.
HeldBack(s) == {Team[a] : a \in {b \in s.taken \ s.late : s.health[b] = "unhealthy"}}
\* What the servers said is enough to say the release is bad for everyone (rollout.rs: TEAMS_TO_HALT, SHARE_TO_HALT).
JudgedBad(s) ==
    /\ ~s.finished
    /\ Cardinality(HeldBack(s)) >= 2
    /\ 4 * Cardinality(HeldBack(s)) >= Cardinality({Team[a] : a \in s.taken})

Init ==
    /\ fails \in MayFail
    /\ idle \in SUBSET MayIdle
    /\ rec = [stage |-> 1, halted |-> FALSE, finished |-> FALSE, taken |-> {}, late |-> {},
              health |-> [a \in Agents |-> "none"]]
    /\ snap = [c \in Planes |-> rec]
    /\ version = [a \in Agents |-> "old"]
    /\ previous = [a \in Agents |-> "none"]
    /\ inbox = [a \in Agents |-> "none"]
    /\ gone \in {[a \in Agents |-> a \in late] : late \in SUBSET MayBeLate}
    /\ killed = FALSE
    /\ away = "never"
    /\ unreached = {}

\* Control plane c writes `new`: by compare-and-set, only if the record is still what c read.
Write(c, new) ==
    /\ NoCas \/ rec = snap[c]
    /\ rec' = new
    /\ snap' = [snap EXCEPT ![c] = new]

Read(c) ==
    /\ snap[c] # rec
    /\ snap' = [snap EXCEPT ![c] = rec]
    /\ UNCHANGED <<chosen, rec, version, previous, inbox, gone, killed, absence>>

\* Whether a server's call is answered.
InReach == away # "now"

\* The servers a stage counts: those that call in, of teams the release is not held back from.
Counted(s) == {a \in Agents : ~gone[a] /\ Team[a] \notin HeldBack(s) /\ (WaitsForAll \/ a \notin idle)}
\* Those stage s reaches: its share of them, and one at least, the next in order where the first are left out.
Reached(s) == {a \in Counted(s) : Cohort[a] <= Max(s.stage, Min({Cohort[b] : b \in Counted(s)}))}

\* a claims, and the stage reaches it: c records that it took the release, then answers "take".
Offer(c, a) ==
    LET s == snap[c]
        \* Nobody took it for long, with every stage reached: it had finished before a asked. How long has no clock
        \* here, so it may or may not have been.
        quiet == s.stage = 3 /\ \A b \in s.taken : s.health[b] # "pending"
    IN
    /\ InReach
    /\ ~gone[a]
    /\ a \notin idle
    /\ ~s.halted
    /\ a \in Reached(s)
    /\ a \notin s.taken
    /\ version[a] = "old"
    /\ inbox[a] = "none"
    /\ \E finished \in {s.finished, s.finished \/ quiet} :
       LET took == [s EXCEPT !.taken = @ \cup {a}, !.health[a] = "pending", !.finished = finished,
                             !.late = IF finished THEN @ \cup {a} ELSE @] IN
       IF AnswerFirst /\ ~(NoCas \/ rec = snap[c])
       THEN UNCHANGED <<rec, snap>>
       ELSE Write(c, took)
    /\ inbox' = [inbox EXCEPT ![a] = "take"]
    /\ UNCHANGED <<chosen, version, previous, gone, killed, absence>>

\* s with server a unhealthy, and the rollout halted if what the servers said is now enough to.
Unhealthy(s, a) ==
    LET said == [s EXCEPT !.health[a] = "unhealthy"] IN
    [said EXCEPT !.halted = @ \/ JudgedBad(said) \/ OneForAll]

\* a claims again after taking it: on the new version, healthy if the release passed its checks; on the old
\* one, unhealthy, but where it went back only because nobody was there to be called (`Excuse`).
Report(c, a) ==
    LET s == snap[c]
        healthy == version[a] = "new" /\ a \notin fails
    IN
    /\ InReach
    /\ a \notin unreached \/ BlamesServers \/ s.halted \/ Team[a] \in HeldBack(s)
    /\ ~gone[a]
    /\ a \in s.taken
    /\ s.health[a] = "pending"
    /\ inbox[a] = "none"
    /\ previous[a] = "old"
    /\ Write(c, IF healthy THEN [s EXCEPT !.health[a] = "healthy"] ELSE Unhealthy(s, a))
    /\ unreached' = unreached \ {a}
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, away>>

\* a says it went back because it could not reach a control plane, and the control planes were away: it is told to take
\* the release again, once.
Excuse(c, a) ==
    LET s == snap[c] IN
    /\ InReach
    /\ ~BlamesServers
    /\ ~s.halted
    /\ Team[a] \notin HeldBack(s)
    /\ ~gone[a]
    /\ a \in unreached
    /\ s.health[a] = "pending"
    /\ inbox[a] = "none"
    /\ Write(c, s)
    /\ inbox' = [inbox EXCEPT ![a] = "take"]
    /\ unreached' = unreached \ {a}
    /\ UNCHANGED <<chosen, version, previous, gone, killed, away>>

\* a took it and has not called in for ten minutes: unhealthy. Every server that still calls in has called within ten
\* minutes of the control planes being there; counted from when it took the release instead, it may not have.
TimeOut(c, a) ==
    LET s == snap[c] IN
    /\ InReach
    /\ gone[a] \/ (BlamesServers /\ away = "were")
    /\ a \in s.taken
    /\ s.health[a] = "pending"
    /\ Write(c, Unhealthy(s, a))
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, absence>>

Advance(c) ==
    LET s == snap[c]
        took == {a \in s.taken : Team[a] \notin HeldBack(s)}
    IN
    /\ InReach
    /\ ~s.halted
    /\ s.stage < 3
    /\ took # {}
    /\ Eager \/ Reached(s) \subseteq s.taken
    /\ Naive \/ \A a \in took : s.health[a] = "healthy"
    /\ Write(c, [s EXCEPT !.stage = @ + 1])
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, absence>>

Kill(c) ==
    LET s == snap[c] IN
    /\ ~s.halted
    /\ Write(c, [s EXCEPT !.halted = TRUE])
    /\ killed' = TRUE
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, absence>>

\* a claims on the new version while the rollout is halted, or held back from its team: it is told to go back.
TellBack(a) ==
    /\ InReach
    /\ ~gone[a]
    /\ rec.halted \/ Team[a] \in HeldBack(rec)
    /\ a \in rec.taken
    /\ version[a] = "new"
    /\ inbox[a] = "none"
    /\ inbox' = [inbox EXCEPT ![a] = "back"]
    /\ UNCHANGED <<chosen, rec, snap, version, previous, gone, killed, absence>>

Take(a) ==
    /\ ~gone[a]
    /\ inbox[a] = "take"
    /\ version' = [version EXCEPT ![a] = "new"]
    /\ previous' = [previous EXCEPT ![a] = "old"]
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ UNCHANGED <<chosen, rec, snap, gone, killed, absence>>

GoBack(a) ==
    /\ ~gone[a]
    /\ inbox[a] = "back"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ UNCHANGED <<chosen, rec, snap, previous, gone, killed, absence>>

\* The release does not start on a: after three starts the script before each start puts the old one back.
Fail(a) ==
    /\ ~gone[a]
    /\ a \in fails
    /\ version[a] = "new"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ UNCHANGED <<chosen, rec, snap, previous, inbox, gone, killed, absence>>

\* The control planes go out of every server's reach, and are back in it.
GoAway ==
    /\ MayBeAway
    /\ away = "never"
    /\ away' = "now"
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, gone, killed, unreached>>

ComeBack ==
    /\ away = "now"
    /\ away' = "were"
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, gone, killed, unreached>>

\* a, on trial, has had no call answered for five minutes: it goes back by itself.
GiveUp(a) ==
    /\ away = "now"
    /\ ~gone[a]
    /\ version[a] = "new"
    /\ rec.health[a] = "pending"
    /\ inbox[a] = "none"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ unreached' = unreached \cup {a}
    /\ UNCHANGED <<chosen, rec, snap, previous, inbox, gone, killed, away>>

Vanish(a) ==
    /\ a \in MayVanish
    /\ ~gone[a]
    /\ gone' = [gone EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, killed, absence>>

\* A server that was away as the rollout started calls in, on the version it ran then.
Arrive(a) ==
    /\ a \in MayBeLate \ MayVanish
    /\ gone[a]
    /\ gone' = [gone EXCEPT ![a] = FALSE]
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, killed, absence>>

Here == {a \in Agents : ~gone[a]}
\* Where the rollout may rest: every server is where the record leaves it.
Settled(a) ==
    \/ gone[a]
    \/ rec.halted /\ version[a] = "old"
    \/ Team[a] \in HeldBack(rec) /\ version[a] = "old"
    \/ a \in idle
    \/ rec.health[a] = "healthy"
    \/ a \in rec.late /\ rec.health[a] = "unhealthy" /\ version[a] = "old"
Rest ==
    /\ InReach
    /\ rec.halted \/ rec.stage = 3 \/ Counted(rec) = {}
    /\ \A a \in Agents : Settled(a) /\ (inbox[a] = "none" \/ gone[a])
    /\ UNCHANGED vars

\* What control planes and servers do on their own, each step of it nearer to an end.
Work ==
    \/ \E c \in Planes : Read(c) \/ Advance(c)
    \/ \E c \in Planes, a \in Agents : Offer(c, a) \/ Report(c, a) \/ Excuse(c, a) \/ TimeOut(c, a)
    \/ \E a \in Agents : TellBack(a) \/ Take(a) \/ GoBack(a) \/ Fail(a)
    \/ ComeBack

Next ==
    \/ Work
    \/ \E c \in Planes : Kill(c)
    \/ \E a \in Agents : Vanish(a) \/ Arrive(a) \/ GiveUp(a)
    \/ GoAway
    \/ Rest

\* Nobody has to press the kill switch, and no server has to vanish, or to come back.
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

-----------------------------------------------------------------------------
TypeOK ==
    /\ fails \in SUBSET Agents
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

\* A bad release, one that runs on no server, never passes its current rollout stage: it never leaves the canary.
BadNeverPassesCanary == fails = Agents => rec.stage = 1

\* No stage is passed before every server it reached that still calls in has taken the release, but for those of teams
\* it is held back from and those that never ask.
NoStageSkipped ==
    \A a \in Agents : (Cohort[a] < rec.stage /\ a \in Counted(rec)) => a \in rec.taken

\* The teams with a server that could say anything but "healthy": one the release does not run on, or that says so, or
\* that does not call in.
Doubtful == {Team[a] : a \in fails \cup {b \in Agents : gone[b] /\ b \in MayVanish}}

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

\* Unless it is halted, the release reaches every server it runs on that asks for work, but for the teams it is held
\* back from: one that never asks keeps it from nobody else.
ReachesAllItRunsOn ==
    <>[](\/ rec.halted
         \/ \A a \in Agents :
               gone[a] \/ a \in idle \/ a \in fails \/ version[a] = "new" \/ Team[a] \in HeldBack(rec))
=============================================================================
