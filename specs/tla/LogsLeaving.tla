---------------------------- MODULE LogsLeaving ----------------------------
(***************************************************************************)
(* Log lines on their way to PostHog (decision 0262): requests on many     *)
(* threads put lines in one buffer, which never waits, and one loop takes  *)
(* them out in batches, each tried once. The control plane has two such    *)
(* buffers, which share nothing, each with a loop and a count of its own;  *)
(* this is the model of either:                                            *)
(*   its own lines           bins/control-plane/src/posthog_logs.rs;       *)
(*   the lines from servers  bins/control-plane/src/server_lines.rs.       *)
(* An agent has one too, which the control plane empties in PostHog's      *)
(* place (bins/agent/src/lines_leaving.rs); turning that one on and off    *)
(* is LinesSwitch.tla's.                                                   *)
(*                                                                         *)
(* A line that finds the buffer full is dropped, and counted in a second   *)
(* step, by the request's own thread. So is a line from a server that is   *)
(* not let in though there may be room: its server is past its limit, or   *)
(* no line could be made of what it sent. A batch PostHog does not take,   *)
(* in time or at all, is dropped and counted by the loop. The loop says on *)
(* standard error how many were dropped since it last said so, at most     *)
(* once a minute. PostHog may answer, refuse or be silent for ever, and    *)
(* the requests may stop at any moment.                                    *)
(*                                                                         *)
(* Naive picks a broken version, for the must-fail configs:                *)
(*   "clears"  reads the count and sets it to zero in two steps;           *)
(*   "echoes"  puts the line that says so in the buffer as any other;      *)
(*   "batches" says so only as a batch ends, not when all is quiet.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxLines,   \* lines the requests write
    Room,       \* lines the buffer holds
    Batch,      \* lines sent at once, at most
    Naive       \* "none", "clears", "echoes" or "batches"

VARIABLES
    written,    \* lines the requests have written
    waiting,    \* lines in the buffer
    uncounted,  \* lines that found it full or were not let in, their threads about to count them
    full,       \* the count those threads and the loop share
    sending,    \* lines in the batch on its way; 0 when there is none
    refused,    \* lines of batches not taken, not yet told
    taken,      \* lines PostHog took
    told,       \* dropped lines standard error has told of
    read,       \* what "clears" has read of `full`, plus one; 0 when nothing
    minute,     \* whether the minute since it last told is still running
    ended       \* whether a batch ended and nothing has been told since

vars == <<written, waiting, uncounted, full, sending, refused, taken, told, read, minute, ended>>

Least(a, b) == IF a < b THEN a ELSE b

Init ==
    /\ written = 0 /\ waiting = 0 /\ uncounted = 0 /\ full = 0
    /\ sending = 0 /\ refused = 0 /\ taken = 0 /\ told = 0
    /\ read = 0 /\ minute = FALSE /\ ended = FALSE

\* A request writes a line: in the buffer, or dropped. Nothing it could wait for.
Write ==
    /\ written < MaxLines
    /\ written' = written + 1
    /\ IF waiting < Room
       THEN waiting' = waiting + 1 /\ UNCHANGED uncounted
       ELSE uncounted' = uncounted + 1 /\ UNCHANGED waiting
    /\ UNCHANGED <<full, sending, refused, taken, told, read, minute, ended>>

\* A line that is not let in, whether or not there is room: past its server's limit, or not a line at all.
NotLetIn ==
    /\ written < MaxLines
    /\ written' = written + 1
    /\ uncounted' = uncounted + 1
    /\ UNCHANGED <<waiting, full, sending, refused, taken, told, read, minute, ended>>

\* A thread counts what it dropped: one line, or several of one call at once.
Count ==
    /\ \E n \in 1..uncounted :
        /\ uncounted' = uncounted - n
        /\ full' = full + n
    /\ UNCHANGED <<written, waiting, sending, refused, taken, told, read, minute, ended>>

\* The loop takes what waits, as much as goes in a batch or less, when no other batch is on its way.
Send ==
    /\ sending = 0 /\ read = 0
    /\ \E n \in 1..Least(waiting, Batch) :
        /\ sending' = n
        /\ waiting' = waiting - n
    /\ UNCHANGED <<written, uncounted, full, refused, taken, told, read, minute, ended>>

\* The batch ends: taken, refused, or out of time.
End ==
    /\ sending > 0
    /\ \/ taken' = taken + sending /\ UNCHANGED refused
       \/ refused' = refused + sending /\ UNCHANGED taken
    /\ sending' = 0
    /\ ended' = TRUE
    /\ UNCHANGED <<written, waiting, uncounted, full, told, read, minute>>

MayTell ==
    /\ sending = 0
    /\ ~minute
    /\ full + refused > 0
    /\ Naive = "batches" => ended

\* The count is read and set to zero in one step.
Tell ==
    /\ MayTell
    /\ Naive # "clears"
    /\ told' = told + full + refused
    /\ full' = 0
    /\ refused' = 0
    /\ minute' = TRUE
    /\ ended' = FALSE
    /\ IF Naive = "echoes"
       THEN IF waiting < Room
            THEN waiting' = waiting + 1 /\ UNCHANGED uncounted
            ELSE uncounted' = uncounted + 1 /\ UNCHANGED waiting
       ELSE UNCHANGED <<waiting, uncounted>>
    /\ UNCHANGED <<written, sending, taken, read>>

ReadCount ==
    /\ MayTell
    /\ Naive = "clears"
    /\ read = 0
    /\ read' = full + 1
    /\ UNCHANGED <<written, waiting, uncounted, full, sending, refused, taken, told, minute, ended>>

ClearCount ==
    /\ read > 0
    /\ told' = told + (read - 1) + refused
    /\ full' = 0
    /\ refused' = 0
    /\ read' = 0
    /\ minute' = TRUE
    /\ ended' = FALSE
    /\ UNCHANGED <<written, waiting, uncounted, sending, taken>>

MinutePasses ==
    /\ minute
    /\ minute' = FALSE
    /\ UNCHANGED <<written, waiting, uncounted, full, sending, refused, taken, told, read, ended>>

Settled == waiting = 0 /\ uncounted = 0 /\ sending = 0 /\ taken + told = written

Rest == Settled /\ UNCHANGED vars

Next == Write \/ NotLetIn \/ Count \/ Send \/ End \/ Tell \/ ReadCount \/ ClearCount \/ MinutePasses \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Count) /\ WF_vars(Send) /\ WF_vars(End) /\ WF_vars(MinutePasses)
    /\ SF_vars(Tell) /\ SF_vars(ReadCount) /\ WF_vars(ClearCount)

-----------------------------------------------------------------------------
TypeOK ==
    /\ written \in 0..MaxLines /\ waiting \in 0..Room /\ uncounted \in 0..MaxLines
    /\ full \in 0..MaxLines /\ sending \in 0..Batch /\ refused \in 0..MaxLines
    /\ taken \in 0..MaxLines /\ told \in 0..MaxLines /\ read \in 0..(MaxLines + 1)
    /\ minute \in BOOLEAN /\ ended \in BOOLEAN

\* Each line a request wrote is in one place: on its way, taken, or dropped and counted. None goes unseen, and nothing
\* is there that no request wrote.
EachLineAccounted == written = waiting + uncounted + full + sending + refused + taken + told

\* At most once a minute.
OnceAMinute == [][told' # told => ~minute]_vars

\* Whatever PostHog does, each line ends as taken or told of, and then all is quiet.
EveryLineSettles == <>[]Settled
=============================================================================
