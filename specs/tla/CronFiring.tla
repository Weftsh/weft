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
(* A move (decision 0071, Moves.tla) takes production from one server to   *)
(* another while both route it: the one it leaves is its home until the    *)
(* switch and forwards from then on, for as long as a custom domain still  *)
(* reaches it, which here may be for good.                                 *)
(*                                                                         *)
(* An agent reads its own server's clock, which may be wrong for a while   *)
(* (a machine started before its time was set, or restored from a          *)
(* snapshot) and is then set right. A watermark a little past the clock    *)
(* means those minutes are covered: a small step back fires nothing twice. *)
(* One further past it was left by a wrong clock and counts as none.       *)
(*                                                                         *)
(* A watermark may be there and not be readable (a disk that fails). Which *)
(* minutes it covers is then not known: the check that finds it so writes  *)
(* it anew, up to now, and fires nothing.                                  *)
(*                                                                         *)
(* Naive = TRUE: no watermark; a check fires the current minute whenever   *)
(* this server is production, as a loop that asks "does the schedule match *)
(* now?" would.                                                            *)
(* Forgetful = TRUE: the watermark is kept in memory only, so a restart    *)
(* covers the current minute again.                                        *)
(* Trusting = TRUE: any watermark past the clock means covered, as agents  *)
(* before 21 December 2026 read it.                                        *)
(* Guessing = TRUE: a watermark that cannot be read counts as none, as     *)
(* agents before 30 December 2026 took it.                                 *)
(* Moving names which of its parts in a move a server fires in: "home" is  *)
(* where production is placed, leaving or arrived; "routed" is every       *)
(* server that routes it, as the agent once did; "arrived" leaves out the  *)
(* server it is leaving, as the rule for its processes does.               *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Servers,
    MaxMinute,      \* time runs from minute 0 to MaxMinute
    MaxDeploys,     \* how often production may move at once, by a deploy
    MaxMoves,       \* how often it may move with both servers routing it
    Offsets,        \* how far ahead a server's clock may be, in minutes, 0 among them
    Drifting,       \* the servers whose clocks may be off
    MaxClockMoves,  \* how often a clock may be set, wrong or right
    MaxUnreads,     \* how often a watermark may stop being readable
    Slip,           \* how far past the clock a watermark still means covered
    Naive,
    Forgetful,
    Trusting,
    Guessing,
    Moving

ASSUME Moving \in {"home", "routed", "arrived"}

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
    unread,     \* unread[s]: whether s's watermark is there and cannot be read
    unreads,    \* how often one stopped being readable
    kept,       \* whether production's server fired in the last minute
    held,       \* servers that have held production at some point
    to,         \* the server a move not yet switched takes production to, or None
    forwards,   \* the servers a switched move left, which still route production
    booked      \* how often a move was booked

moving == <<to, forwards, booked>>
reading == <<unread, unreads>>
vars == <<now, prod, deploys, up, off, moves, back, mark, fired, kept, held, moving, reading>>

None == "none"
Never == -2
Max(S) == CHOOSE x \in S: \A y \in S: y <= x
Minutes == 0..(MaxMinute + Max(Offsets))
Clock(s) == now + off[s]
\* The watermark a check goes by: one a wrong clock left counts as none, which covers the current minute alone.
After(s) == IF unread[s] \/ (~Trusting /\ mark[s] > Clock(s) + Slip) THEN Clock(s) - 1 ELSE mark[s]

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
    /\ to = None
    /\ forwards = {}
    /\ booked = 0
    /\ unread = [s \in Servers |-> FALSE]
    /\ unreads = 0

Tick ==
    /\ now < MaxMinute
    /\ (Settled /\ prod # None) => (up[prod] /\ After(prod) >= Clock(prod))
    /\ now' = now + 1
    /\ UNCHANGED <<prod, deploys, up, off, moves, back, mark, fired, kept, held, moving, reading>>

\* A deploy built on s goes live.
Deploy(s) ==
    /\ ~Settled
    /\ deploys < MaxDeploys
    /\ prod' = s
    /\ deploys' = deploys + 1
    /\ held' = held \cup {s}
    /\ to' = None
    /\ forwards' = {}
    /\ UNCHANGED <<now, up, off, moves, back, mark, fired, kept, booked, reading>>

\* A move is booked: s has the build from here on, and production stays where it is until the switch.
Book(s) ==
    /\ ~Settled
    /\ booked < MaxMoves
    /\ prod \notin {None, s}
    /\ to = None
    /\ to' = s
    /\ forwards' = forwards \ {s}
    /\ booked' = booked + 1
    /\ UNCHANGED <<now, prod, deploys, up, off, moves, back, mark, fired, kept, held, reading>>

Switch ==
    /\ ~Settled
    /\ to # None
    /\ prod' = to
    /\ held' = held \cup {to}
    /\ forwards' = forwards \cup {prod}
    /\ to' = None
    /\ UNCHANGED <<now, deploys, up, off, moves, back, mark, fired, kept, booked, reading>>

\* The forwarding window ends, or the custom domain no longer reaches s.
Forget(s) ==
    /\ s \in forwards
    /\ forwards' = forwards \ {s}
    /\ UNCHANGED <<now, prod, deploys, up, off, moves, back, mark, fired, kept, held, to, booked, reading>>

\* Server s's clock is set: wrong, or right again.
SetClock(s, ahead) ==
    /\ ~Settled
    /\ s \in Drifting
    /\ moves < MaxClockMoves
    /\ ahead # off[s]
    /\ off' = [off EXCEPT ![s] = ahead]
    /\ moves' = moves + 1
    /\ back' = IF ahead + Slip < off[s] THEN [back EXCEPT ![s] = @ + 1] ELSE back
    /\ UNCHANGED <<now, prod, deploys, up, mark, fired, kept, held, moving, reading>>

Start(s) ==
    /\ ~up[s]
    /\ up' = [up EXCEPT ![s] = TRUE]
    /\ mark' = IF mark[s] = Never \/ Forgetful THEN [mark EXCEPT ![s] = Clock(s) - 1] ELSE mark
    /\ UNCHANGED <<now, prod, deploys, off, moves, back, fired, kept, held, moving, reading>>

Crash(s) ==
    /\ up[s]
    /\ up' = [up EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<now, prod, deploys, off, moves, back, mark, fired, kept, held, moving, reading>>

\* Server s's watermark, written once, can no longer be read.
Unread(s) ==
    /\ ~Settled
    /\ unreads < MaxUnreads
    /\ mark[s] # Never
    /\ ~unread[s]
    /\ unread' = [unread EXCEPT ![s] = TRUE]
    /\ unreads' = unreads + 1
    /\ UNCHANGED <<now, prod, deploys, up, off, moves, back, mark, fired, kept, held, moving>>

Bump(n) == IF n < 3 THEN n + 1 ELSE 3

\* Whether s, by the routes it has just read, fires production's crons.
Fires(s) ==
    CASE Moving = "home" -> prod = s
      [] Moving = "routed" -> prod = s \/ to = s \/ s \in forwards
      [] Moving = "arrived" -> prod = s /\ to = None

Check(s) ==
    /\ up[s]
    /\ IF Naive
       THEN /\ prod = s
            /\ fired' = [fired EXCEPT ![s][Clock(s)] = Bump(@)]
            /\ UNCHANGED mark
       ELSE /\ After(s) < Clock(s)
            /\ mark' = [mark EXCEPT ![s] = Clock(s)]
            /\ fired' = IF Fires(s) /\ (Guessing \/ ~unread[s])
                        THEN [fired EXCEPT ![s] =
                                [m \in Minutes |-> IF m > After(s) /\ m <= Clock(s) THEN Bump(@[m]) ELSE @[m]]]
                        ELSE fired
    /\ kept' = (kept \/ (prod = s /\ now = MaxMinute))
    /\ unread' = [unread EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<now, prod, deploys, up, off, moves, back, held, moving, unreads>>

Next ==
    \/ Tick
    \/ Switch
    \/ \E s \in Servers:
        \/ Deploy(s) \/ Start(s) \/ Crash(s) \/ Check(s) \/ Book(s) \/ Forget(s) \/ Unread(s)
        \/ \E ahead \in Offsets: SetClock(s, ahead)

Spec == Init /\ [][Next]_vars /\ WF_vars(Tick) /\ \A s \in Servers: WF_vars(Check(s))

TypeOK ==
    /\ now \in 0..MaxMinute
    /\ prod \in Servers \cup {None}
    /\ up \in [Servers -> BOOLEAN]
    /\ off \in [Servers -> Offsets]
    /\ mark \in [Servers -> {Never, -1} \cup Minutes]
    /\ fired \in [Servers -> [Minutes -> 0..3]]
    /\ kept \in BOOLEAN
    /\ unread \in [Servers -> BOOLEAN]
    /\ unreads \in 0..MaxUnreads
    /\ to \in Servers \cup {None}
    /\ to # None => to # prod
    /\ forwards \subseteq Servers \ {prod}

\* A server never fires the same scheduled minute twice, restarts and a clock put back a little included. Each time its
\* clock goes back further, a minute it had covered comes round again, and may fire once more.
AtMostOncePerServer == \A s \in Servers, m \in Minutes: fired[s][m] <= 1 + back[s]

\* Only a server that has held production fires, and, while its clock has never been off, never ahead of the time.
OnlyProductionFires ==
    \A s \in Servers, m \in Minutes: fired[s][m] > 0 => s \in held /\ ((moves = 0 /\ off[s] = 0) => m <= now)

\* No server fires but the one production is placed on as it checks, whoever else routes it through a move.
OnlyItsHomeFires == [][\A s \in Servers: fired'[s] # fired[s] => prod = s]_vars

\* And that one fires the minute it checks in, the server a move is taking production off included: the server it
\* moves to has covered that minute already, so nobody would. All but the check that could not read its watermark.
ItsHomeAlwaysFires ==
    [][\A s \in Servers: up[s] /\ up'[s] /\ mark'[s] # mark[s] /\ ~unread[s] /\ prod = s => fired'[s][Clock(s)] > 0]_vars

\* Once production stays put on a running server whose clock is right, whatever its clock said before, its schedule
\* fires: in the last minute, always.
SettledProductionFires ==
    (<>[](prod # None /\ up[prod] /\ off[prod] = 0)) => <>kept

=============================================================================
