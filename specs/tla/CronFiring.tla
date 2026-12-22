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
(* An agent reads its own server's clock, which may be wrong for a while   *)
(* (a machine started before its time was set, or restored from a          *)
(* snapshot) and is then set right. A watermark a little past the clock    *)
(* means those minutes are covered: a small step back fires nothing twice. *)
(* One further past it was left by a wrong clock and counts as none.       *)
(*                                                                         *)
(* Naive = TRUE: no watermark; a check fires the current minute whenever   *)
(* this server is production, as a loop that asks "does the schedule match *)
(* now?" would.                                                            *)
(* Forgetful = TRUE: the watermark is kept in memory only, so a restart    *)
(* covers the current minute again.                                        *)
(* Trusting = TRUE: any watermark past the clock means covered, as agents  *)
(* before 21 December 2026 read it.                                        *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Servers,
    MaxMinute,      \* time runs from minute 0 to MaxMinute
    MaxDeploys,     \* how often production may move
    Offsets,        \* how far ahead a server's clock may be, in minutes, 0 among them
    Drifting,       \* the servers whose clocks may be off
    MaxClockMoves,  \* how often a clock may be set, wrong or right
    Slip,           \* how far past the clock a watermark still means covered
    Naive,
    Forgetful,
    Trusting

VARIABLES
    now,        \* the current minute, in truth
    prod,       \* the server holding the production build, or None
    deploys,
    up,         \* which agents are running
    off,        \* off[s]: how far ahead of the truth server s's clock is
    moves,      \* how often a clock has been set
    back,       \* back[s]: how often s's clock went back further than Slip
    mark,       \* each agent's watermark: the last minute it covered; Never before its first start
    fired,      \* fired[s][m]: how often server s fired scheduled minute m (capped at 3)
    kept,       \* whether production's server fired in the last minute
    held        \* servers that have held production at some point

vars == <<now, prod, deploys, up, off, moves, back, mark, fired, kept, held>>

None == "none"
Never == -2
Max(S) == CHOOSE x \in S: \A y \in S: y <= x
Minutes == 0..(MaxMinute + Max(Offsets))
Clock(s) == now + off[s]
\* The watermark a check goes by: one a wrong clock left counts as none, which covers the current minute alone.
After(s) == IF ~Trusting /\ mark[s] > Clock(s) + Slip THEN Clock(s) - 1 ELSE mark[s]

\* The last minutes, in which nothing moves and production's server runs and checks in each, so the model can ask what a
\* settled one does: as many as a watermark may be ahead, one in which it is read, and the one asked about.
Settled == now >= MaxMinute - Slip - 1

Init ==
    /\ now = 0
    /\ prod \in Servers \cup {None}
    /\ deploys = 0
    /\ up = [s \in Servers |-> FALSE]
    /\ off \in {o \in [Servers -> Offsets] : \A s \in Servers \ Drifting: o[s] = 0}
    /\ moves = 0
    /\ back = [s \in Servers |-> 0]
    /\ mark = [s \in Servers |-> Never]
    /\ fired = [s \in Servers |-> [m \in Minutes |-> 0]]
    /\ kept = FALSE
    /\ held = {prod} \cap Servers

Tick ==
    /\ now < MaxMinute
    /\ (Settled /\ prod # None) => (up[prod] /\ After(prod) >= Clock(prod))
    /\ now' = now + 1
    /\ UNCHANGED <<prod, deploys, up, off, moves, back, mark, fired, kept, held>>

\* A deploy built on s goes live.
Deploy(s) ==
    /\ ~Settled
    /\ deploys < MaxDeploys
    /\ prod' = s
    /\ deploys' = deploys + 1
    /\ held' = held \cup {s}
    /\ UNCHANGED <<now, up, off, moves, back, mark, fired, kept>>

\* Server s's clock is set: wrong, or right again.
SetClock(s, to) ==
    /\ ~Settled
    /\ s \in Drifting
    /\ moves < MaxClockMoves
    /\ to # off[s]
    /\ off' = [off EXCEPT ![s] = to]
    /\ moves' = moves + 1
    /\ back' = IF to + Slip < off[s] THEN [back EXCEPT ![s] = @ + 1] ELSE back
    /\ UNCHANGED <<now, prod, deploys, up, mark, fired, kept, held>>

Start(s) ==
    /\ ~up[s]
    /\ up' = [up EXCEPT ![s] = TRUE]
    /\ mark' = IF mark[s] = Never \/ Forgetful THEN [mark EXCEPT ![s] = Clock(s) - 1] ELSE mark
    /\ UNCHANGED <<now, prod, deploys, off, moves, back, fired, kept, held>>

Crash(s) ==
    /\ up[s]
    /\ up' = [up EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<now, prod, deploys, off, moves, back, mark, fired, kept, held>>

Bump(n) == IF n < 3 THEN n + 1 ELSE 3

Check(s) ==
    /\ up[s]
    /\ IF Naive
       THEN /\ prod = s
            /\ fired' = [fired EXCEPT ![s][Clock(s)] = Bump(@)]
            /\ UNCHANGED mark
       ELSE /\ After(s) < Clock(s)
            /\ mark' = [mark EXCEPT ![s] = Clock(s)]
            /\ fired' = IF prod = s
                        THEN [fired EXCEPT ![s] =
                                [m \in Minutes |-> IF m > After(s) /\ m <= Clock(s) THEN Bump(@[m]) ELSE @[m]]]
                        ELSE fired
    /\ kept' = (kept \/ (prod = s /\ now = MaxMinute))
    /\ UNCHANGED <<now, prod, deploys, up, off, moves, back, held>>

Next ==
    \/ Tick
    \/ \E s \in Servers: Deploy(s) \/ Start(s) \/ Crash(s) \/ Check(s) \/ \E to \in Offsets: SetClock(s, to)

Spec == Init /\ [][Next]_vars /\ WF_vars(Tick) /\ \A s \in Servers: WF_vars(Check(s))

TypeOK ==
    /\ now \in 0..MaxMinute
    /\ prod \in Servers \cup {None}
    /\ up \in [Servers -> BOOLEAN]
    /\ off \in [Servers -> Offsets]
    /\ mark \in [Servers -> {Never, -1} \cup Minutes]
    /\ fired \in [Servers -> [Minutes -> 0..3]]
    /\ kept \in BOOLEAN

\* A server never fires the same scheduled minute twice, restarts and a clock put back a little included. Each time its
\* clock goes back further, a minute it had covered comes round again, and may fire once more.
AtMostOncePerServer == \A s \in Servers, m \in Minutes: fired[s][m] <= 1 + back[s]

\* Only a server that has held production fires, and, while its clock has never been off, never ahead of the time.
OnlyProductionFires ==
    \A s \in Servers, m \in Minutes: fired[s][m] > 0 => s \in held /\ ((moves = 0 /\ off[s] = 0) => m <= now)

\* Once production stays put on a running server whose clock is right, whatever its clock said before, its schedule
\* fires: in the last minute, always.
SettledProductionFires ==
    (<>[](prod # None /\ up[prod] /\ off[prod] = 0)) => <>kept

=============================================================================
