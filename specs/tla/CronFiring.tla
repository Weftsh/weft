----------------------------- MODULE CronFiring -----------------------------
(***************************************************************************)
(* A project's cron jobs, fired by the agents (bins/agent/src/crons.rs).   *)
(*                                                                         *)
(* Every agent checks its crons once a minute, in a thread of its own. A   *)
(* check covers the minutes since the agent last checked (its watermark)   *)
(* up to now, and fires them only if, by the routes it has just read, the  *)
(* production build is on its own server. The watermark is written to disk *)
(* before anything fires, so a restart picks up where it stopped; a first  *)
(* start covers the current minute and nothing before it. Production moves *)
(* to another server when a deploy builds there; servers crash and start   *)
(* again. Every minute is scheduled: what a schedule matches is            *)
(* arithmetic, and is tested in crates/domain/src/cron.rs.                 *)
(*                                                                         *)
(* Naive = TRUE: no watermark; a check fires the current minute whenever   *)
(* this server is production, as a loop that asks "does the schedule match *)
(* now?" would.                                                            *)
(* Forgetful = TRUE: the watermark is kept in memory only, so a restart    *)
(* covers the current minute again.                                        *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Servers,
    MaxMinute,      \* time runs from minute 0 to MaxMinute
    MaxDeploys,     \* how often production may move
    Naive,
    Forgetful

VARIABLES
    now,        \* the current minute
    prod,       \* the server holding the production build, or None
    deploys,
    up,         \* which agents are running
    mark,       \* each agent's watermark: the last minute it covered; Never before its first start
    fired,      \* fired[s][m]: how often server s fired minute m (capped at 2)
    held        \* servers that have held production at some point

vars == <<now, prod, deploys, up, mark, fired, held>>

None == "none"
Never == -2
Minutes == 0..MaxMinute

Init ==
    /\ now = 0
    /\ prod = None
    /\ deploys = 0
    /\ up = [s \in Servers |-> FALSE]
    /\ mark = [s \in Servers |-> Never]
    /\ fired = [s \in Servers |-> [m \in Minutes |-> 0]]
    /\ held = {}

Tick ==
    /\ now < MaxMinute
    /\ now' = now + 1
    /\ UNCHANGED <<prod, deploys, up, mark, fired, held>>

\* A deploy built on s goes live. Not in the last minute, so the model can ask what a settled minute does.
Deploy(s) ==
    /\ now < MaxMinute
    /\ deploys < MaxDeploys
    /\ prod' = s
    /\ deploys' = deploys + 1
    /\ held' = held \cup {s}
    /\ UNCHANGED <<now, up, mark, fired>>

Start(s) ==
    /\ ~up[s]
    /\ up' = [up EXCEPT ![s] = TRUE]
    /\ mark' = IF mark[s] = Never \/ Forgetful THEN [mark EXCEPT ![s] = now - 1] ELSE mark
    /\ UNCHANGED <<now, prod, deploys, fired, held>>

Crash(s) ==
    /\ up[s]
    /\ up' = [up EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<now, prod, deploys, mark, fired, held>>

Bump(n) == IF n < 2 THEN n + 1 ELSE 2

Check(s) ==
    /\ up[s]
    /\ IF Naive
       THEN /\ prod = s
            /\ fired' = [fired EXCEPT ![s][now] = Bump(@)]
            /\ UNCHANGED mark
       ELSE /\ mark[s] < now
            /\ mark' = [mark EXCEPT ![s] = now]
            /\ fired' = IF prod = s
                        THEN [fired EXCEPT ![s] =
                                [m \in Minutes |-> IF m > mark[s] /\ m <= now THEN Bump(@[m]) ELSE @[m]]]
                        ELSE fired
    /\ UNCHANGED <<now, prod, deploys, up, held>>

Next ==
    \/ Tick
    \/ \E s \in Servers: Deploy(s) \/ Start(s) \/ Crash(s) \/ Check(s)

Spec == Init /\ [][Next]_vars /\ WF_vars(Tick) /\ \A s \in Servers: WF_vars(Check(s))

TypeOK ==
    /\ now \in Minutes
    /\ prod \in Servers \cup {None}
    /\ up \in [Servers -> BOOLEAN]
    /\ mark \in [Servers -> {Never} \cup -1..MaxMinute]
    /\ fired \in [Servers -> [Minutes -> 0..2]]

\* A server never fires the same scheduled minute twice, restarts included.
AtMostOncePerServer == \A s \in Servers, m \in Minutes: fired[s][m] <= 1

\* Only a server that has held production fires, and never ahead of the clock.
OnlyProductionFires ==
    \A s \in Servers, m \in Minutes: fired[s][m] > 0 => s \in held /\ m <= now

\* Once production stays put on a running server, its schedule fires: the last minute, which no deploy
\* interrupts, always does.
SettledProductionFires ==
    (<>[](prod # None /\ up[prod])) => <>(\E s \in Servers: fired[s][MaxMinute] > 0)

=============================================================================
