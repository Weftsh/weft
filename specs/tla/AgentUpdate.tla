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
(* taken the release and every server that took it has run it for an hour, *)
(* but for teams it is held back from, whose place the next servers take.  *)
(* Time has no number here, only two hours that pass: a server's own, from *)
(* its first call on the release (`HourOver`), and the quiet one, from the *)
(* last take or the end of the last server's hour (`QuietPasses`). After   *)
(* that one, whoever asks stands in for a server that never does.          *)
(*                                                                         *)
(* The release may run on a server and break its apps. That server finds   *)
(* out within its hour and says so in a claim, if it still calls and a      *)
(* control plane is there: it is unhealthy from then on, as one that went   *)
(* back is, but still runs the release, so it is told to go back itself     *)
(* where the rollout has finished and nobody else is.                       *)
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
    MayBeAway,  \* whether the control planes may be out of every server's reach, once
    MayBreak,   \* the choices of servers the release runs on and breaks the apps of
    \* Broken versions, each TRUE in a must-fail config:
    Naive,          \* a stage advances once its servers have the release, without waiting for their health reports
    Eager,          \* or once those that took it are healthy, not waiting for the others it reaches to take it
    NoCas,          \* a control plane writes back what it read, changed, even if another wrote the record since
    AnswerFirst,    \* a server is told to take the release whether or not writing that it took it succeeds
    OneForAll,      \* one unhealthy server halts the rollout for every team's, whenever it took the release
    WaitsForAll,    \* a stage waits for a server it reaches as long as it calls in, though it never takes the release
    BlamesServers,  \* the control planes being out of reach is held against the server it happened to
    NoHour,         \* a stage advances once its servers are healthy, which leaves no time to see what is wrong
    QuietFromTake,  \* the quiet hour counts from the last take alone, so it is over before that server's own is
    FinishesAtOnce, \* a last stage that began in a quiet hour has finished with it: nobody's word halts it any more
    Deaf,           \* the hour is waited, and what servers say of their apps passed over
    LeavesLate      \* a server that says so once the rollout has finished is not told to go back

\* The canary always reaches at least one server (rollout.rs: every stage reaches one at least).
ASSUME \E a \in Agents : Cohort[a] = 1

VARIABLES
    fails,      \* the servers the release does not run on, or that say so
    breaks,     \* the servers whose apps it breaks, or that say so
    idle,       \* the servers that call in and never ask for work
    rec,        \* the rollout as stored: [stage, halted, finished, taken, late, health]
    snap,       \* snap[c]: what control plane c last read of it
    version,    \* version[a]: "old" or "new"
    previous,   \* previous[a]: the version a ran before the release, or "none" if it never took it
    inbox,      \* inbox[a]: the answer on its way to a: "none", "take" or "back"
    gone,       \* gone[a]: a does not call in: not yet, or no more
    killed,     \* the kill switch was pressed
    away,       \* the control planes are out of reach: "never" yet, "now", or they "were"
    unreached,  \* the servers that went back because they could not reach them, and have not said so yet
    soaked,     \* the servers whose hour since their first call on the release is over
    quiet       \* the hour with nothing new: 0 not over, 1 over, 2 over and an hour in the last stage as well

vars == <<fails, breaks, idle, rec, snap, version, previous, inbox, gone, killed, away, unreached, soaked, quiet>>
chosen == <<fails, breaks, idle>>
absence == <<away, unreached>>
hours == <<soaked, quiet>>

\* "silent": unhealthy, as its apps stopped answering after its first call on the release (rollout.rs: `healthy_at` is kept).
Health == {"none", "pending", "healthy", "unhealthy", "silent"}
Bad == {"unhealthy", "silent"}
Record == [stage : 1..3, halted : BOOLEAN, finished : BOOLEAN, taken : SUBSET Agents, late : SUBSET Agents,
           health : [Agents -> Health]]

Max(m, n) == IF m > n THEN m ELSE n
Min(S) == CHOOSE n \in S : \A m \in S : n <= m

\* The teams the release is held back from: a server of theirs took it before the rollout finished and was unhealthy.
HeldBack(s) == {Team[a] : a \in {b \in s.taken \ s.late : s.health[b] \in Bad}}
\* What the servers said is enough to say the release is bad for everyone (rollout.rs: TEAMS_TO_HALT, SHARE_TO_HALT).
JudgedBad(s) ==
    /\ ~s.finished
    /\ Cardinality(HeldBack(s)) >= 2
    /\ 4 * Cardinality(HeldBack(s)) >= Cardinality({Team[a] : a \in s.taken})

Init ==
    /\ fails \in MayFail
    /\ breaks \in MayBreak
    /\ fails \cap breaks = {}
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
    /\ soaked = {}
    /\ quiet = 0

\* Control plane c writes `new`: by compare-and-set, only if the record is still what c read.
Write(c, new) ==
    /\ NoCas \/ rec = snap[c]
    /\ rec' = new
    /\ snap' = [snap EXCEPT ![c] = new]

Read(c) ==
    /\ snap[c] # rec
    /\ snap' = [snap EXCEPT ![c] = rec]
    /\ UNCHANGED <<chosen, rec, version, previous, inbox, gone, killed, absence, hours>>

\* Whether a server's call is answered.
InReach == away # "now"

\* The servers a stage counts: those that call in, of teams the release is not held back from.
Counted(s) == {a \in Agents : ~gone[a] /\ Team[a] \notin HeldBack(s)}
\* Those stage s reaches: its share of them, and one at least, the next in order where the first are left out.
Reached(s) == {a \in Counted(s) : Cohort[a] <= Max(s.stage, Min({Cohort[b] : b \in Counted(s)}))}

\* The servers that run the release and have not for an hour.
InHour(s) == {a \in s.taken : s.health[a] = "healthy" /\ a \notin soaked}
Pending(s) == {a \in s.taken : s.health[a] = "pending"}
\* Nobody took the release for an hour, nobody is in its own, and nobody has yet to say how it went (rollout.rs: quiet).
Quiet(s) == ~WaitsForAll /\ quiet > 0 /\ (QuietFromTake \/ InHour(s) \cup Pending(s) = {})
\* Then the rollout has finished, once it was as long in its last stage.
Finished(s) == s.finished \/ (s.stage = 3 /\ Quiet(s) /\ (FinishesAtOnce \/ quiet = 2))

\* a claims, and the stage reaches it, or it is quiet and a stands in for one that never asks: c records that it took the release, then answers "take".
Offer(c, a) ==
    LET s == snap[c]
        took == [s EXCEPT !.taken = @ \cup {a}, !.health[a] = "pending", !.finished = Finished(s),
                          !.late = IF Finished(s) THEN @ \cup {a} ELSE @]
    IN
    /\ InReach
    /\ ~gone[a]
    /\ a \notin idle
    /\ ~s.halted
    /\ a \in Reached(s) \/ (a \in Counted(s) /\ Quiet(s))
    /\ a \notin s.taken
    /\ version[a] = "old"
    /\ inbox[a] = "none"
    /\ IF AnswerFirst /\ ~(NoCas \/ rec = snap[c])
       THEN UNCHANGED <<rec, snap>>
       ELSE Write(c, took)
    /\ inbox' = [inbox EXCEPT ![a] = "take"]
    /\ quiet' = 0
    /\ UNCHANGED <<chosen, version, previous, gone, killed, absence, soaked>>

\* s with server a unhealthy, `as` one of Bad, and the rollout halted if what the servers said is now enough to.
Unhealthy(s, a, as) ==
    LET said == [s EXCEPT !.health[a] = as] IN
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
    /\ Write(c, IF healthy THEN [s EXCEPT !.health[a] = "healthy"] ELSE Unhealthy(s, a, "unhealthy"))
    /\ unreached' = unreached \ {a}
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, away, hours>>

\* Whether a has its apps silent on the release and can still say so.
CanSay(a) == ~Deaf /\ InReach /\ ~gone[a] /\ a \in breaks /\ version[a] = "new"

\* a, in its hour, says in a claim that apps of its stopped answering after it took the release. Its hour ends with that,
\* so the quiet one begins.
AppsSilent(c, a) ==
    /\ CanSay(a)
    /\ a \in InHour(snap[c])
    /\ inbox[a] = "none"
    /\ Write(c, Unhealthy(snap[c], a, "silent"))
    /\ quiet' = 0
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, absence, soaked>>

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
    /\ quiet' = 0
    /\ UNCHANGED <<chosen, version, previous, gone, killed, away, soaked>>

\* a took it and has not called in for ten minutes: unhealthy. Every server that still calls in has called within ten
\* minutes of the control planes being there; counted from when it took the release instead, it may not have.
TimeOut(c, a) ==
    LET s == snap[c] IN
    /\ InReach
    /\ gone[a] \/ (BlamesServers /\ away = "were")
    /\ a \in s.taken
    /\ s.health[a] = "pending"
    /\ Write(c, Unhealthy(s, a, "unhealthy"))
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, absence, hours>>

\* Whether s moves on to its next stage. Others stand in for the servers it reaches that did not take the release in the
\* quiet hour: as many of them.
MovesOn(s) ==
    LET took == {a \in s.taken : Team[a] \notin HeldBack(s)}
        others == Quiet(s) /\ Cardinality(took) >= Cardinality(Reached(s))
    IN
    /\ ~s.halted
    /\ s.stage < 3
    /\ took # {}
    /\ Eager \/ Reached(s) \subseteq s.taken \/ others
    /\ Naive \/ \A a \in took : s.health[a] = "healthy"
    /\ NoHour \/ took \cap InHour(s) = {}

Advance(c) ==
    /\ InReach
    /\ MovesOn(snap[c])
    /\ Write(c, [snap[c] EXCEPT !.stage = @ + 1])
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, absence, hours>>

Kill(c) ==
    LET s == snap[c] IN
    /\ ~s.halted
    /\ Write(c, [s EXCEPT !.halted = TRUE])
    /\ killed' = TRUE
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, absence, hours>>

\* a claims on the new version while the rollout is halted, or held back from its team, or after it said that its apps are
\* silent, whenever it took the release: it is told to go back.
TellBack(a) ==
    /\ InReach
    /\ ~gone[a]
    /\ rec.halted \/ Team[a] \in HeldBack(rec) \/ (rec.health[a] = "silent" /\ ~LeavesLate)
    /\ a \in rec.taken
    /\ version[a] = "new"
    /\ inbox[a] = "none"
    /\ inbox' = [inbox EXCEPT ![a] = "back"]
    /\ UNCHANGED <<chosen, rec, snap, version, previous, gone, killed, absence, hours>>

Take(a) ==
    /\ ~gone[a]
    /\ inbox[a] = "take"
    /\ version' = [version EXCEPT ![a] = "new"]
    /\ previous' = [previous EXCEPT ![a] = "old"]
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ UNCHANGED <<chosen, rec, snap, gone, killed, absence, hours>>

GoBack(a) ==
    /\ ~gone[a]
    /\ inbox[a] = "back"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ UNCHANGED <<chosen, rec, snap, previous, gone, killed, absence, hours>>

\* The release does not start on a: after three starts the script before each start puts the old one back.
Fail(a) ==
    /\ ~gone[a]
    /\ a \in fails
    /\ version[a] = "new"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ UNCHANGED <<chosen, rec, snap, previous, inbox, gone, killed, absence, hours>>

\* The control planes go out of every server's reach, and are back in it.
GoAway ==
    /\ MayBeAway
    /\ away = "never"
    /\ away' = "now"
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, gone, killed, unreached, hours>>

ComeBack ==
    /\ away = "now"
    /\ away' = "were"
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, gone, killed, unreached, hours>>

\* a, on trial, has had no call answered for five minutes: it goes back by itself.
GiveUp(a) ==
    /\ away = "now"
    /\ ~gone[a]
    /\ version[a] = "new"
    /\ rec.health[a] = "pending"
    /\ inbox[a] = "none"
    /\ version' = [version EXCEPT ![a] = previous[a]]
    /\ unreached' = unreached \cup {a}
    /\ UNCHANGED <<chosen, rec, snap, previous, inbox, gone, killed, away, hours>>

Vanish(a) ==
    /\ a \in MayVanish
    /\ ~gone[a]
    /\ gone' = [gone EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, killed, absence, hours>>

\* A server that was away as the rollout started calls in, on the version it ran then.
Arrive(a) ==
    /\ a \in MayBeLate \ MayVanish
    /\ gone[a]
    /\ gone' = [gone EXCEPT ![a] = FALSE]
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, killed, absence, hours>>

\* A halted rollout and a finished one wait for nothing more: what time does to them is left out.
Waits == ~rec.halted /\ ~rec.finished

\* a has run the release for an hour, counted from its first call on it. If its apps are silent it has said so by then.
HourOver(a) ==
    /\ Waits
    /\ ~CanSay(a)
    /\ a \in InHour(rec)
    /\ soaked' = soaked \cup {a}
    /\ quiet' = IF QuietFromTake THEN quiet ELSE 0
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, gone, killed, absence>>

\* An hour passes with nothing new. While a control plane is there, by then every server the stage reaches that asks for
\* work has asked, every one that took the release has said how it went or is overdue, and the stage moved on if it may.
QuietPasses ==
    /\ Waits
    /\ quiet = 0 \/ (quiet = 1 /\ rec.stage = 3)
    /\ QuietFromTake \/ InHour(rec) = {}
    /\ InReach =>
          /\ Pending(rec) = {}
          /\ ~MovesOn(rec)
          /\ Reached(rec) \subseteq rec.taken \cup idle
    /\ quiet' = quiet + 1
    /\ UNCHANGED <<chosen, rec, snap, version, previous, inbox, gone, killed, absence, soaked>>

\* Where the rollout may rest: every server is where the record leaves it.
Settled(a) ==
    \/ gone[a]
    \/ rec.halted /\ version[a] = "old"
    \/ Team[a] \in HeldBack(rec) /\ version[a] = "old"
    \/ a \in idle
    \/ rec.health[a] = "healthy"
    \/ a \in rec.late /\ rec.health[a] \in Bad /\ version[a] = "old"
Rest ==
    /\ InReach
    /\ rec.halted \/ rec.stage = 3 \/ Counted(rec) = {}
    /\ \A a \in Agents : Settled(a) /\ (inbox[a] = "none" \/ gone[a])
    /\ UNCHANGED vars

\* What control planes and servers do on their own, each step of it nearer to an end.
Work ==
    \/ \E c \in Planes : Read(c) \/ Advance(c)
    \/ \E c \in Planes, a \in Agents : Offer(c, a) \/ Report(c, a) \/ Excuse(c, a) \/ TimeOut(c, a)
                                   \/ AppsSilent(c, a)
    \/ \E a \in Agents : TellBack(a) \/ Take(a) \/ GoBack(a) \/ Fail(a)
    \/ \E a \in Agents : HourOver(a)
    \/ QuietPasses
    \/ ComeBack

Next ==
    \/ Work
    \/ \E c \in Planes : Kill(c)
    \/ \E a \in Agents : Vanish(a) \/ Arrive(a) \/ GiveUp(a)
    \/ GoAway
    \/ Rest

\* Nobody has to press the kill switch, and no server has to vanish, or to come back.
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)
=============================================================================
