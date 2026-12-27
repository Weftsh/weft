---------------------------- MODULE LinesSwitch ----------------------------
(***************************************************************************)
(* The agent's own switch for its lines (decision 0939): threads put lines *)
(* in one buffer while it is on, one thread sends them in batches, and the *)
(* control plane says in two kinds of answers whether its team has it on:  *)
(* to a claim, and to a batch. The answers are on their way side by side,  *)
(* so one may tell of what the team has changed since                      *)
(* (bins/agent/src/lines_leaving.rs).                                      *)
(*                                                                         *)
(* How dropped lines are counted and told of is LogsLeaving.tla's to hold, *)
(* and lines that were let go of because the switch is off are not         *)
(* dropped: nobody asked for them.                                         *)
(*                                                                         *)
(* A batch on its way as the agent is told to stop cannot be called back.  *)
(* The control plane reads the team's switch for every batch and passes    *)
(* none on.                                                                *)
(*                                                                         *)
(* Naive picks a broken version, for the must-fail configs:                *)
(*   "peeks"   a thread looks at the switch in one step and puts its line  *)
(*             in the buffer in another, without looking again;            *)
(*   "keeps"   what waited stays in the buffer as the agent is told to     *)
(*             stop, for the next time it is on;                           *)
(*   "revives" the answer to a batch turns it on as well as off.           *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Threads,    \* threads of the agent that write lines
    MaxLines,   \* lines they write in all
    MaxFlips,   \* times the team changes its mind
    Naive       \* "none", "peeks", "keeps" or "revives"

VARIABLES
    team,       \* whether the team has it on, at the control plane
    flips,      \* times it was changed
    on,         \* the agent's switch
    heard,      \* what the last answer to a claim said
    stops,      \* times the agent was told to stop
    peeked,     \* for each thread, `stops` as it saw the switch on, plus one; 0 when it is not between the two steps
    written,    \* lines written
    waiting,    \* the lines in the buffer: for each value of `stops`, how many were written then
    claim,      \* the answer to a claim on its way: "none", "on" or "off"
    batch       \* the batch on its way: "none", "asked", or its answer, "on" or "off"

vars == <<team, flips, on, heard, stops, peeked, written, waiting, claim, batch>>

Eras == 0..(2 * MaxFlips + 2)
Said == IF team THEN "on" ELSE "off"
Empty == [era \in Eras |-> 0]

Init ==
    /\ team = FALSE /\ flips = 0
    /\ on = FALSE /\ heard = FALSE /\ stops = 0
    /\ peeked = [t \in Threads |-> 0]
    /\ written = 0 /\ waiting = Empty
    /\ claim = "none" /\ batch = "none"

Flip ==
    /\ flips < MaxFlips
    /\ team' = ~team
    /\ flips' = flips + 1
    /\ UNCHANGED <<on, heard, stops, peeked, written, waiting, claim, batch>>

\* A thread sees the switch on, and makes its line, which takes a while.
Look(t) ==
    /\ on /\ written < MaxLines /\ peeked[t] = 0
    /\ peeked' = [peeked EXCEPT ![t] = stops + 1]
    /\ written' = written + 1
    /\ UNCHANGED <<team, flips, on, heard, stops, waiting, claim, batch>>

\* It puts the line in, if the switch is still on and was not off in between, under the lock that turning it takes.
\* `stops` is the time it looked, so what it puts in is as old as that.
Put(t) ==
    /\ peeked[t] > 0
    /\ IF Naive = "peeks" \/ (on /\ peeked[t] = stops + 1)
       THEN waiting' = [waiting EXCEPT ![peeked[t] - 1] = @ + 1]
       ELSE UNCHANGED waiting
    /\ peeked' = [peeked EXCEPT ![t] = 0]
    /\ UNCHANGED <<team, flips, on, heard, stops, written, claim, batch>>

\* What waits is let go of in the step that turns it off.
Stop ==
    /\ on' = FALSE
    /\ stops' = IF on THEN stops + 1 ELSE stops
    /\ waiting' = IF Naive = "keeps" THEN waiting ELSE Empty

\* The control plane reads the team's switch, and its answer is on its way.
AnswerClaim ==
    /\ claim = "none"
    /\ claim' = Said
    /\ UNCHANGED <<team, flips, on, heard, stops, peeked, written, waiting, batch>>

HearClaim ==
    /\ claim # "none"
    /\ claim' = "none"
    /\ heard' = (claim = "on")
    /\ IF claim = "on" THEN on' = TRUE /\ UNCHANGED <<stops, waiting>> ELSE Stop
    /\ UNCHANGED <<team, flips, peeked, written, batch>>

\* The one thread that sends takes all that waits.
Send ==
    /\ batch = "none" /\ waiting # Empty
    /\ batch' = "asked"
    /\ waiting' = Empty
    /\ UNCHANGED <<team, flips, on, heard, stops, peeked, written, claim>>

AnswerBatch ==
    /\ batch = "asked"
    /\ batch' = Said
    /\ UNCHANGED <<team, flips, on, heard, stops, peeked, written, waiting, claim>>

\* The answer comes, or the call runs out of time and says nothing.
HearBatch ==
    /\ batch \in {"on", "off"}
    /\ batch' = "none"
    /\ IF batch = "off" THEN Stop
       ELSE /\ on' = (on \/ Naive = "revives")
            /\ UNCHANGED <<stops, waiting>>
    /\ UNCHANGED <<team, flips, heard, peeked, written, claim>>

OutOfTime ==
    /\ batch # "none"
    /\ batch' = "none"
    /\ UNCHANGED <<team, flips, on, heard, stops, peeked, written, waiting, claim>>

Next ==
    \/ Flip \/ AnswerClaim \/ HearClaim \/ Send \/ AnswerBatch \/ HearBatch \/ OutOfTime
    \/ \E t \in Threads : Look(t) \/ Put(t)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(AnswerClaim) /\ WF_vars(HearClaim)
    /\ WF_vars(Send) /\ WF_vars(HearBatch \/ OutOfTime)
    /\ \A t \in Threads : WF_vars(Put(t))

-----------------------------------------------------------------------------
TypeOK ==
    /\ team \in BOOLEAN /\ flips \in 0..MaxFlips /\ on \in BOOLEAN /\ heard \in BOOLEAN
    /\ stops \in Eras /\ peeked \in [Threads -> 0..(2 * MaxFlips + 3)]
    /\ written \in 0..MaxLines /\ waiting \in [Eras -> 0..MaxLines]
    /\ claim \in {"none", "on", "off"} /\ batch \in {"none", "asked", "on", "off"}

\* While it is off nothing is kept for later.
OffKeepsNothing == ~on => waiting = Empty

\* What waits was written since the agent was last told to stop: none from before is sent once it is on again.
NothingFromBefore == \A era \in Eras : waiting[era] > 0 => era = stops

\* Only the answer to a claim turns it on, and none that has been taken back since.
OnlyAClaimTurnsItOn == on => heard

\* Once a team that turned it off leaves it so, the agent stops and sends nothing more, whatever becomes of its calls.
StopsInTheEnd == []<>team \/ <>[](~on /\ waiting = Empty /\ batch = "none")
=============================================================================
