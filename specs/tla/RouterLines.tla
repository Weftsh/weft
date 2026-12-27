---------------------------- MODULE RouterLines ----------------------------
(***************************************************************************)
(* The router's own lines on their way to the agent beside it (decision    *)
(* 1336, issue #269): the agent holds a datagram socket at a path in its   *)
(* data folder while its team has the server switched on                   *)
(* (bins/agent/src/router_lines.rs), and each router looks the path up and *)
(* hands its line over (bins/router/src/lines_leaving.rs). There are two   *)
(* routers while one takes over from the other. The agent may be told to   *)
(* stop and to go on, may end and be started again, and may stand still    *)
(* for ever with the socket in its hand.                                   *)
(*                                                                         *)
(* How the switch itself gets its value is LinesSwitch.tla's to hold, and  *)
(* what becomes of a line in the buffer, or of one dropped, is             *)
(* LogsLeaving.tla's.                                                      *)
(*                                                                         *)
(* Naive picks a broken version, for the must-fail configs:                *)
(*   "waits"  a router whose line finds no room waits for some;            *)
(*   "trusts" a line read is kept if the switch is on now, whatever it was *)
(*            when the socket was made;                                    *)
(*   "keeps"  the agent lets go of the socket only when it sees the switch *)
(*            off, not when it was off and on again between two looks;     *)
(*   "leaves" an agent that starts leaves the file of the one before it.   *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Routers,    \* the routers there are
    MaxLines,   \* lines they write in all
    Room,       \* datagrams that wait in a socket, at most
    MaxTurns,   \* times the switch turns, a restart of the agent that turns it off included
    MaxStarts,  \* times the agent is started again
    Naive       \* "none", "waits", "trusts", "keeps" or "leaves"

VARIABLES
    up,         \* whether the agent runs
    still,      \* whether it stands still, which is for ever
    on,         \* its switch
    stops,      \* times it was told to stop since it started, which is all it remembers of that
    turns,      \* times the switch turned in all: a history, which no step reads
    starts,     \* times the agent was started again
    sockets,    \* sockets made in all; each is known by its number
    path,       \* the socket the file leads to, whether or not an agent still holds it; 0 when there is no file
    held,       \* the socket the agent holds; 0 when none
    seen,       \* `stops` as the reading thread saw the switch on, plus one; 0 when it has not
    queue,      \* the lines in the held socket, each as when it was written: `turns` then, or 0 if the switch was off
    hand,       \* the line just read and not yet kept, as a sequence of one or none
    kept,       \* the lines in the agent's buffer
    looked,     \* for each router, the socket its line is on the way to; 0 when it is not handing one over
    carries,    \* for each router, that line, as in `queue`
    written     \* lines written

vars == <<up, still, on, stops, turns, starts, sockets, path, held, seen, queue, hand, kept, looked, carries, written>>
agent == <<up, still, on, stops, turns, starts, sockets, path, held, seen, hand, kept>>
routers == <<looked, carries, written>>

Awake == up /\ ~still
Since == on /\ seen = stops + 1

Init ==
    /\ up = TRUE /\ still = FALSE /\ on = FALSE /\ stops = 0 /\ turns = 0 /\ starts = 0
    /\ sockets = 0 /\ path = 0 /\ held = 0 /\ seen = 0
    /\ queue = <<>> /\ hand = <<>> /\ kept = <<>>
    /\ looked = [r \in Routers |-> 0] /\ carries = [r \in Routers |-> 0] /\ written = 0

-----------------------------------------------------------------------------
\* A router writes a line and looks the path up. No file: the switch is off, and the line is only in its journal.
Write(r) ==
    /\ written < MaxLines /\ looked[r] = 0
    /\ written' = written + 1
    /\ looked' = [looked EXCEPT ![r] = path]
    /\ carries' = [carries EXCEPT ![r] = IF on THEN turns ELSE 0]
    /\ UNCHANGED <<agent, queue>>

\* It puts the line in that socket, or drops it: nobody holds it any more, or it has no room.
HandOver(r) ==
    /\ looked[r] # 0
    /\ Naive = "waits" => (looked[r] # held \/ Len(queue) < Room)
    /\ queue' = IF looked[r] = held /\ Len(queue) < Room THEN Append(queue, carries[r]) ELSE queue
    /\ looked' = [looked EXCEPT ![r] = 0]
    /\ carries' = [carries EXCEPT ![r] = 0]
    /\ UNCHANGED <<agent, written>>

-----------------------------------------------------------------------------
TurnOn ==
    /\ Awake /\ ~on /\ turns < MaxTurns
    /\ on' = TRUE /\ turns' = turns + 1
    /\ UNCHANGED <<up, still, stops, starts, sockets, path, held, seen, queue, hand, kept, routers>>

\* What is in the buffer is let go of in the same step.
TurnOff ==
    /\ Awake /\ on /\ turns < MaxTurns
    /\ on' = FALSE /\ turns' = turns + 1 /\ stops' = stops + 1 /\ kept' = <<>>
    /\ UNCHANGED <<up, still, starts, sockets, path, held, seen, queue, hand, routers>>

\* The reading thread sees the switch on, and makes its socket a moment later.
See ==
    /\ Awake /\ held = 0 /\ seen = 0 /\ on
    /\ seen' = stops + 1
    /\ UNCHANGED <<up, still, on, stops, turns, starts, sockets, path, held, queue, hand, kept, routers>>

\* A file that is there already is in the way.
Make ==
    /\ Awake /\ held = 0 /\ seen # 0 /\ path = 0
    /\ sockets' = sockets + 1 /\ held' = sockets + 1 /\ path' = sockets + 1
    /\ queue' = <<>>
    /\ UNCHANGED <<up, still, on, stops, turns, starts, seen, hand, kept, routers>>

Read ==
    /\ Awake /\ held # 0 /\ hand = <<>> /\ queue # <<>>
    /\ hand' = <<Head(queue)>> /\ queue' = Tail(queue)
    /\ UNCHANGED <<up, still, on, stops, turns, starts, sockets, path, held, seen, kept, routers>>

\* It keeps the line, if the switch has been on since before the socket was made, under the lock that turning it takes.
Keep ==
    /\ Awake /\ hand # <<>>
    /\ kept' = IF Since \/ (Naive = "trusts" /\ on) THEN kept \o hand ELSE kept
    /\ hand' = <<>>
    /\ UNCHANGED <<up, still, on, stops, turns, starts, sockets, path, held, seen, queue, routers>>

\* It looks between two lines, and takes the socket away with all that is in it.
LetGo ==
    /\ Awake /\ held # 0 /\ hand = <<>>
    /\ IF Naive = "keeps" THEN ~on ELSE ~Since
    /\ held' = 0 /\ path' = 0 /\ seen' = 0 /\ queue' = <<>>
    /\ UNCHANGED <<up, still, on, stops, turns, starts, sockets, hand, kept, routers>>

\* The buffer goes to the control plane.
Send ==
    /\ Awake /\ kept # <<>>
    /\ kept' = <<>>
    /\ UNCHANGED <<up, still, on, stops, turns, starts, sockets, path, held, seen, queue, hand, routers>>

\* The agent ends, at any moment: the file stays, and all it had in memory is gone.
End ==
    /\ up /\ starts < MaxStarts
    /\ up' = FALSE /\ still' = FALSE /\ on' = FALSE /\ stops' = 0
    /\ turns' = IF on THEN turns + 1 ELSE turns
    /\ held' = 0 /\ seen' = 0 /\ queue' = <<>> /\ hand' = <<>> /\ kept' = <<>>
    /\ UNCHANGED <<starts, sockets, path, routers>>

Start ==
    /\ ~up
    /\ up' = TRUE /\ starts' = starts + 1
    /\ path' = IF Naive = "leaves" THEN path ELSE 0
    /\ UNCHANGED <<still, on, stops, turns, sockets, held, seen, queue, hand, kept, routers>>

StandStill ==
    /\ Awake /\ still' = TRUE
    /\ UNCHANGED <<up, on, stops, turns, starts, sockets, path, held, seen, queue, hand, kept, routers>>

Reads == See \/ Make \/ Read \/ Keep \/ LetGo

Next ==
    \/ TurnOn \/ TurnOff \/ Reads \/ Send \/ End \/ Start \/ StandStill
    \/ \E r \in Routers : Write(r) \/ HandOver(r)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(See) /\ WF_vars(Make) /\ WF_vars(Read) /\ WF_vars(Keep) /\ WF_vars(LetGo)
    /\ \A r \in Routers : WF_vars(HandOver(r))

-----------------------------------------------------------------------------
Lines == 0..(MaxTurns + 1)

TypeOK ==
    /\ up \in BOOLEAN /\ still \in BOOLEAN /\ on \in BOOLEAN
    /\ stops \in Lines /\ turns \in Lines /\ starts \in 0..MaxStarts
    /\ path \in 0..sockets /\ held \in 0..sockets /\ seen \in 0..(MaxTurns + 2)
    /\ queue \in Seq(Lines) /\ Len(queue) <= Room /\ hand \in Seq(Lines) /\ kept \in Seq(Lines)
    /\ looked \in [Routers -> 0..sockets] /\ carries \in [Routers -> Lines] /\ written \in 0..MaxLines

\* A line that waits to be sent was written since the switch was last turned on: none from before, none while it was off.
NothingFromBefore == \A n \in 1..Len(kept) : on /\ kept[n] = turns

\* A socket an agent holds is the one the file leads to, so no router hands lines to one that nobody can take away.
HeldIsThere == held # 0 => path = held

\* A router that began to hand a line over is done with it, whatever the agent does or does not do.
RoutersGoOn == \A r \in Routers : looked[r] # 0 ~> looked[r] = 0

\* A line on its way to the socket the agent holds, or one that took its place there, is kept, unless the switch turns.
OnItsWay == held # 0 /\ \E r \in Routers : looked[r] = held
LinesGetThrough == (Awake /\ Since /\ OnItsWay) ~> (kept # <<>> \/ ~(Awake /\ Since))

\* Once the switch stays off there is no file, and once it stays on there is a socket whose lines are kept.
GoneInTheEnd == <>[](Awake /\ ~on) => <>[](path = 0)
ThereInTheEnd == <>[](Awake /\ on) => <>[](held # 0 /\ Since)
=============================================================================
