---------------------------- MODULE AgentReports ----------------------------
(***************************************************************************)
(* Agent reports: what an agent says of its apps beside its claims         *)
(* (bins/agent/src/sending.rs; decision 0043). One kind of report: the     *)
(* minutes, the disk or the states. Each kind has all of this to itself.   *)
(*                                                                         *)
(* The claim loop asks for a report on every turn, and the thread beside a *)
(* job each time it has read the routing table. What there is to say moves *)
(* on meanwhile. The control plane may take a call, fail it, take it with  *)
(* its answer lost, or never answer, and then the agent gives up on it.    *)
(* Told to stop, the agent still ends the job it has, however long that    *)
(* takes, and its loop asks once more after it.                            *)
(*                                                                         *)
(* Mode "one": whoever asks leaves a mark and goes on. One sender takes    *)
(* the mark away, then reads what there is to say, sends it where that is  *)
(* not what was taken last, and looks again once the call has ended.       *)
(* "waits": whoever asks sends it and waits for the answer, as it was.     *)
(* "each": a thread of its own for each ask. "drops": an ask made while    *)
(* one is under way is let go. "late": the sender takes the mark away only *)
(* after it has read. "forgets": what was sent counts as taken, whatever   *)
(* the answer. "leaves": the sender ends as the agent is told to stop.     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Words,      \* how often what there is to say changes
    Faults      \* how many calls fail, lose their answer or get none

Askers == {"claims", "job"}
Slots == {1, 2}         \* calls under way: one sender has the first alone
Alone == Mode \notin {"each", "waits"}
None == [at |-> "none", word |-> 0]

VARIABLES
    word,       \* what there is to say now: a later one is a higher number
    asked,      \* the mark
    sender,     \* "looks", "reads" or "sends", or "left"
    holds,      \* the word it read before it took the mark away ("late")
    calls,      \* by slot: "way" to the control plane, or "taken" with its answer to come
    said,       \* the last word the agent knows was taken
    taken,      \* the one the control plane has
    faults,
    stop,       \* the agent was told to stop
    over,       \* and nobody asks any more
    \* What the claims read, and no rule does.
    sent,       \* the newest word a call was made with
    wanted,     \* the word there was at the last ask
    due         \* the same, of the last ask since which no call fails any more

vars == <<word, asked, sender, holds, calls, said, taken, faults, stop, over, sent, wanted, due>>

TypeOK ==
    /\ word \in 0..Words /\ holds \in 0..Words /\ said \in 0..Words /\ taken \in 0..Words
    /\ sent \in 0..Words /\ wanted \in 0..Words /\ due \in 0..Words
    /\ asked \in BOOLEAN /\ stop \in BOOLEAN /\ over \in BOOLEAN
    /\ sender \in {"looks", "reads", "sends", "left"}
    /\ calls \in [Slots -> [at : {"none", "way", "taken"}, word : 0..Words]]
    /\ faults \in 0..Faults

Init ==
    /\ word = 0 /\ holds = 0 /\ said = 0 /\ taken = 0 /\ sent = 0 /\ wanted = 0 /\ due = 0
    /\ asked = FALSE /\ stop = FALSE /\ over = FALSE
    /\ sender = "looks"
    /\ calls = [s \in Slots |-> None]
    /\ faults = 0

Free == {s \in Slots : calls[s].at = "none"}

\* A visit, a file written, an app that stops.
Changes ==
    /\ word < Words
    /\ word' = word + 1
    /\ UNCHANGED <<asked, sender, holds, calls, said, taken, faults, stop, over, sent, wanted, due>>

\* A call with `w` in slot `s`, unless that is what was taken last.
Call(s, w) ==
    /\ calls' = IF w = said THEN calls ELSE [calls EXCEPT ![s] = [at |-> "way", word |-> w]]
    /\ sent' = IF w # said /\ w > sent THEN w ELSE sent

\* The claim loop once a turn, and the thread beside a job once it has read the table.
Ask(a) ==
    /\ ~over
    /\ wanted' = word
    /\ due' = IF faults = Faults THEN word ELSE due
    /\ CASE Mode = "waits" -> Free = Slots /\ Call(1, word) /\ UNCHANGED asked
         [] Mode = "each" -> /\ IF Free = {} THEN UNCHANGED <<calls, sent>>
                                ELSE Call(CHOOSE s \in Free : TRUE, word)
                             /\ UNCHANGED asked
         [] Mode = "drops" -> asked' = (asked \/ sender = "looks") /\ UNCHANGED <<calls, sent>>
         [] OTHER -> asked' = TRUE /\ UNCHANGED <<calls, sent>>
    /\ UNCHANGED <<word, sender, holds, said, taken, faults, stop, over>>

\* The sender finds the mark.
Finds ==
    /\ Alone /\ sender = "looks" /\ asked
    /\ sender' = "reads"
    /\ asked' = (Mode = "late")
    /\ holds' = IF Mode = "late" THEN word ELSE 0
    /\ UNCHANGED <<word, calls, said, taken, faults, stop, over, sent, wanted, due>>

\* It reads what there is to say, and sends that where it is news.
Reads ==
    /\ sender = "reads"
    /\ LET w == IF Mode = "late" THEN holds ELSE word IN
        /\ Call(1, w)
        /\ sender' = IF w = said THEN "looks" ELSE "sends"
        /\ said' = IF Mode = "forgets" THEN w ELSE said
    /\ asked' = IF Mode = "late" THEN FALSE ELSE asked
    /\ holds' = 0
    /\ UNCHANGED <<word, taken, faults, stop, over, wanted, due>>

\* With no mark and nobody left to make one, it ends.
Leaves ==
    /\ Alone /\ sender = "looks" /\ ~asked
    /\ IF Mode = "leaves" THEN stop ELSE over
    /\ sender' = "left"
    /\ UNCHANGED <<word, asked, holds, calls, said, taken, faults, stop, over, sent, wanted, due>>

\* The control plane takes a call, in whatever order they come to it.
Takes(s) ==
    /\ calls[s].at = "way"
    /\ calls' = [calls EXCEPT ![s].at = "taken"]
    /\ taken' = calls[s].word
    /\ UNCHANGED <<word, asked, sender, holds, said, faults, stop, over, sent, wanted, due>>

Ends(s) ==
    /\ calls' = [calls EXCEPT ![s] = None]
    /\ sender' = IF Alone THEN "looks" ELSE sender
    /\ UNCHANGED <<word, asked, holds, taken, stop, over, sent, wanted, due>>

Answered(s) ==
    /\ calls[s].at = "taken"
    /\ said' = calls[s].word
    /\ UNCHANGED faults
    /\ Ends(s)

\* Refused, or given up on after fifty seconds: never taken, or taken with nobody told.
Fails(s) ==
    /\ calls[s].at # "none" /\ faults < Faults
    /\ faults' = faults + 1
    /\ UNCHANGED said
    /\ Ends(s)

\* A signal. The job under way goes on, with the thread beside it.
Stop ==
    /\ ~stop /\ stop' = TRUE
    /\ UNCHANGED <<word, asked, sender, holds, calls, said, taken, faults, over, sent, wanted, due>>

\* The claim loop ends, and with it all who ask.
Over ==
    /\ stop /\ ~over /\ over' = TRUE
    /\ UNCHANGED <<word, asked, sender, holds, calls, said, taken, faults, stop, sent, wanted, due>>

\* All was said and the agent has stopped: a place to rest.
Rests == over /\ Free = Slots /\ (Alone => sender = "left") /\ UNCHANGED vars

Next ==
    \/ Changes \/ Finds \/ Reads \/ Leaves \/ Stop \/ Over \/ Rests
    \/ \E a \in Askers : Ask(a)
    \/ \E s \in Slots : Takes(s) \/ Answered(s) \/ Fails(s)

\* Nobody has to ask again, and nothing has to stop. A call that is there ends, one way or another.
Fairness ==
    /\ WF_vars(Finds) /\ WF_vars(Reads) /\ WF_vars(Leaves)
    /\ \A s \in Slots : WF_vars(Takes(s)) /\ WF_vars(Answered(s))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------

\* However many calls are under way, whoever is to ask can, and goes on.
AskingWaitsForNoAnswer == \A a \in Askers : ~over => ENABLED Ask(a)

\* The control plane never has an older word in place of a newer one.
NeverAnOlderWord == [][taken' >= taken]_vars

\* What there was to say at the last ask, or something newer, is sent in the end, whatever became of the calls before.
SentInTheEnd == \A w \in 1..Words : (wanted = w) ~> (sent >= w)

\* What was not taken is sent again: once calls fail no more, the next ask has it taken.
TakenInTheEnd == \A w \in 1..Words : (due = w) ~> (taken >= w)

\* An agent that was told to stop does, once its loop has.
LeavesInTheEnd == over ~> (Free = Slots /\ (Alone => sender = "left"))
=============================================================================
