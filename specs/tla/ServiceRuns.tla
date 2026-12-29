---------------------------- MODULE ServiceRuns ----------------------------
(***************************************************************************)
(* What the control plane and a server do with marketplace services at the *)
(* same time (decision 2051). `ServiceOps` has their backups and restores. *)
(*                                                                         *)
(* One server. The control plane looks for a server for a service, writes  *)
(* its row, deletes it, remembers what the server still has to remove, and *)
(* forgets that on the server's word; it may retire the server. The agent  *)
(* is told what to run and what was deleted. It makes a service's folder,  *)
(* has the runtime start and stop its container, and removes both. What it *)
(* says is kept in `said` for good, so any word may be heard late, twice   *)
(* or never.                                                               *)
(*                                                                         *)
(* What goes wrong, at any point: the agent stops, and the next one knows  *)
(* only what is on the disk and what runs; a container ends; an answer is  *)
(* lost, or leaves out what it should name; the server is silent. A start  *)
(* that an agent asked for outlives it.                                    *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "unnamed": the agent removes the data of what it is not told to run.    *)
(* "forgets": a delete keeps nothing of what the server has to remove.     *)
(* "writes": a report writes the row, there or not.                        *)
(* "looked": a service is placed on the server that was active at the look.*)
(* "order": an answer's services are read before those that were deleted.  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS Services, Most, Endless, Flaw,
    Halves      \* whether an answer may be read in two steps

VARIABLES
    asked,      \* what people did with each service: "none", "looked" (a server was found), "kept" or "deleted"
    row,        \* row[s]: the status in the control plane's row, or "none" where there is no row
    owed,       \* those the server has to remove, as the control plane remembers
    retired,    \* the server is retired, for good
    answer,     \* the answer on its way to the agent, the half of one that was read so far, or Nothing
    told,       \* what the agent was told last, or Nothing: it is in memory alone
    said,       \* said[s]: every word the agent ever said of it
    data,       \* data[s]: its folder is "none", "part" (being made or removed) or "whole"
    mark,       \* mark[s]: what is written in it: "none", "listened" or "gaveup"
    starts,     \* the services this agent has asked the runtime to start, with no answer yet
    left,       \* the same of agents that are gone
    boxes,      \* boxes[s]: how many containers there are on its folder
    listening,  \* those whose container listens
    ending,     \* those whose container the runtime is stopping
    wiped,      \* those whose data was removed, or some of it: for the claims
    away,       \* nothing passes between the server and the control plane
    wrong       \* how often something may go wrong yet (`Endless`: any number of times until it is 0)

control == <<asked, row, owed, retired>>
agent == <<told, starts>>
disk == <<data, mark, wiped>>
runtime == <<left, boxes, listening, ending>>
system == <<control, answer, agent, said, disk, runtime, away>>
vars == <<system, wrong>>

Nothing == [run |-> {}, gone |-> {}, is |-> FALSE]
Words == {"running", "stopped", "failed", "removed"}

\* What a word on how a service runs may change: a part of the table in `ServiceOps`.
Steps == {<<"provisioning", "running">>, <<"provisioning", "failed">>, <<"running", "stopped">>, <<"stopped", "running">>}

Init ==
    /\ asked = [s \in Services |-> "none"] /\ row = [s \in Services |-> "none"]
    /\ owed = {} /\ retired = FALSE
    /\ answer = Nothing /\ told = Nothing /\ said = [s \in Services |-> {}]
    /\ data = [s \in Services |-> "none"] /\ mark = [s \in Services |-> "none"]
    /\ starts = {} /\ left = {} /\ boxes = [s \in Services |-> 0] /\ listening = {} /\ ending = {}
    /\ wiped = {} /\ away = FALSE /\ wrong = Most

Kept == {s \in Services : row[s] # "none"}

-----------------------------------------------------------------------------
\* The control plane.

Looks(s) ==
    /\ asked[s] = "none" /\ ~retired
    /\ asked' = [asked EXCEPT ![s] = "looked"]
    /\ UNCHANGED <<row, owed, retired, answer, agent, said, disk, runtime, away>>

\* The row is written in the step that finds the server active still.
Places(s) ==
    /\ asked[s] = "looked"
    /\ ~retired \/ Flaw = "looked"
    /\ asked' = [asked EXCEPT ![s] = "kept"]
    /\ row' = [row EXCEPT ![s] = "provisioning"]
    /\ UNCHANGED <<owed, retired, answer, agent, said, disk, runtime, away>>

\* Remembered whether or not an answer named it yet: the server may have asked a moment before.
Deletes(s) ==
    /\ asked[s] = "kept"
    /\ asked' = [asked EXCEPT ![s] = "deleted"]
    /\ row' = [row EXCEPT ![s] = "none"]
    /\ owed' = IF Flaw # "forgets" THEN owed \cup {s} ELSE owed
    /\ UNCHANGED <<retired, answer, agent, said, disk, runtime, away>>

\* Refused while a service is on it. It may never answer again, so what it had to remove is forgotten.
Retires ==
    /\ ~retired /\ Kept = {}
    /\ retired' = TRUE /\ owed' = {}
    /\ UNCHANGED <<asked, row, answer, agent, said, disk, runtime, away>>

Answers(run, gone) ==
    /\ ~away /\ ~retired /\ ~answer.is
    /\ answer' = [run |-> run, gone |-> gone, is |-> TRUE]
    /\ answer' # told
    /\ UNCHANGED <<asked, row, owed, retired, agent, said, disk, runtime, away>>

\* The two lists may be read one after the other, and anything happens in between. What was deleted is read first: a service
\* deleted meanwhile is then in neither list, and never in both.
ReadsHalf ==
    /\ Halves /\ ~away /\ ~retired /\ answer = Nothing
    /\ answer' = IF Flaw = "order" THEN [Nothing EXCEPT !.run = Kept] ELSE [Nothing EXCEPT !.gone = owed]
    /\ UNCHANGED <<asked, row, owed, retired, agent, said, disk, runtime, away>>

ReadsTheRest ==
    /\ ~answer.is /\ answer # Nothing
    /\ IF Flaw = "order" THEN Answers(answer.run, owed) ELSE Answers(Kept, answer.gone)

Hears(s, word) ==
    /\ word \in said[s]
    /\ IF word = "removed"
       THEN owed' = owed \ {s} /\ UNCHANGED row
       ELSE /\ <<row[s], word>> \in Steps \/ (Flaw = "writes" /\ row[s] = "none")
            /\ row' = [row EXCEPT ![s] = word]
            /\ UNCHANGED owed
    /\ UNCHANGED <<asked, retired, answer, agent, said, disk, runtime, away>>

-----------------------------------------------------------------------------
\* The agent. Told nothing, it leaves everything as it is.

Receives ==
    /\ answer.is
    /\ told' = answer /\ answer' = Nothing
    /\ UNCHANGED <<control, starts, said, disk, runtime, away>>

Says(s, word) ==
    /\ word \notin said[s]
    /\ said' = [said EXCEPT ![s] = @ \cup {word}]
    /\ UNCHANGED <<control, answer, agent, disk, runtime, away>>

\* It fetches the image and makes the folders. One that stopped half way begins again.
Makes(s) ==
    /\ s \in told.run /\ mark[s] # "gaveup"
    /\ \/ data[s] = "none" /\ data' = [data EXCEPT ![s] = "part"]
       \/ data[s] = "part" /\ data' = [data EXCEPT ![s] = "whole"]
    /\ UNCHANGED <<control, answer, agent, said, mark, wiped, runtime, away>>

AsksToStart(s) ==
    /\ s \in told.run /\ data[s] = "whole" /\ mark[s] # "gaveup"
    /\ boxes[s] = 0 /\ s \notin starts
    /\ starts' = starts \cup {s}
    /\ UNCHANGED <<control, answer, told, said, disk, runtime, away>>

\* It writes down that the service listened, and only then says that it runs.
Marks(s) ==
    /\ s \in told.run /\ s \in listening /\ mark[s] = "none"
    /\ mark' = [mark EXCEPT ![s] = "listened"]
    /\ UNCHANGED <<control, answer, agent, said, data, wiped, runtime, away>>

\* It never listened, for too long: that is written down too, and no agent starts it again.
GivesUp(s) ==
    /\ s \in told.run /\ data[s] # "none" /\ mark[s] = "none"
    /\ mark' = [mark EXCEPT ![s] = "gaveup"]
    /\ UNCHANGED <<control, answer, agent, said, data, wiped, runtime, away>>

SaysHowItRuns(s) ==
    /\ s \in told.run
    /\ \/ mark[s] = "listened" /\ s \in listening /\ Says(s, "running")
       \/ mark[s] = "listened" /\ boxes[s] = 0 /\ Says(s, "stopped")
       \/ mark[s] = "gaveup" /\ boxes[s] = 0 /\ Says(s, "failed")

\* What it is not told to run is stopped, one that is merely not named too.
AsksToStop(s) ==
    /\ told.is /\ (s \notin told.run \/ mark[s] = "gaveup")
    /\ boxes[s] > 0 /\ s \notin ending
    /\ ending' = ending \cup {s} /\ listening' = listening \ {s}
    /\ UNCHANGED <<control, answer, agent, said, disk, left, boxes, away>>

\* The one way to a service's data: the control plane names it as deleted.
MayRemove(s) == s \in told.gone \/ (Flaw = "unnamed" /\ s \notin told.run)

BeginsToRemove(s) ==
    /\ MayRemove(s) /\ boxes[s] = 0
    /\ data[s] = "whole" \/ (data[s] = "part" /\ s \notin wiped)
    /\ data' = [data EXCEPT ![s] = "part"]
    /\ wiped' = wiped \cup {s}
    /\ UNCHANGED <<control, answer, agent, said, mark, runtime, away>>

\* A start left by an agent that is gone may have come in between.
EndsRemoving(s) ==
    /\ MayRemove(s) /\ data[s] = "part" /\ s \in wiped
    /\ data' = [data EXCEPT ![s] = "none"] /\ mark' = [mark EXCEPT ![s] = "none"]
    /\ UNCHANGED <<control, answer, agent, said, wiped, runtime, away>>

\* So it looks once more at what runs after the folder is gone: with no folder, no start can come after that.
SaysRemoved(s) == s \in told.gone /\ data[s] = "none" /\ boxes[s] = 0 /\ Says(s, "removed")

-----------------------------------------------------------------------------
\* The runtime: one call at a time for each service, and it outlives the agent. A start finds what is there and leaves it,
\* also what is being stopped, and does nothing where there is no folder.

Starts(s) ==
    /\ \/ s \in starts /\ starts' = starts \ {s} /\ UNCHANGED left
       \/ s \in left /\ left' = left \ {s} /\ UNCHANGED starts
    /\ boxes' = IF boxes[s] = 0 /\ data[s] # "none" THEN [boxes EXCEPT ![s] = @ + 1] ELSE boxes
    /\ UNCHANGED <<control, answer, told, said, disk, listening, ending, away>>

Listens(s) ==
    /\ boxes[s] > 0 /\ s \notin ending /\ s \notin listening
    /\ listening' = listening \cup {s}
    /\ UNCHANGED <<control, answer, agent, said, disk, left, boxes, ending, away>>

Stopped(s) ==
    /\ s \in ending
    /\ ending' = ending \ {s} /\ boxes' = [boxes EXCEPT ![s] = 0]
    /\ UNCHANGED <<control, answer, agent, said, disk, left, listening, away>>

-----------------------------------------------------------------------------
\* What goes wrong.

Restarts ==
    /\ told' = Nothing /\ answer' = Nothing
    /\ left' = left \cup starts /\ starts' = {}
    /\ UNCHANGED <<control, said, disk, boxes, listening, ending, away>>

Dies(s) ==
    /\ boxes[s] > 0 /\ s \notin ending
    /\ boxes' = [boxes EXCEPT ![s] = 0] /\ listening' = listening \ {s}
    /\ UNCHANGED <<control, answer, agent, said, disk, left, ending, away>>

Loses ==
    /\ answer.is /\ answer' = Nothing
    /\ UNCHANGED <<control, agent, said, disk, runtime, away>>

GoesAway == ~away /\ away' = TRUE /\ UNCHANGED <<control, answer, agent, said, disk, runtime>>
ComesBack == away /\ away' = FALSE /\ UNCHANGED <<control, answer, agent, said, disk, runtime>>

GoesWrong ==
    \/ Restarts \/ Loses \/ GoesAway
    \/ \E s \in Services : Dies(s)
    \/ \E run \in SUBSET Kept, gone \in SUBSET owed : Answers(run, gone)

\* From here on nothing does.
Calms == wrong > 0 /\ wrong' = 0 /\ UNCHANGED system

-----------------------------------------------------------------------------
\* What the agent does for a service, one step after another, and the runtime.
Tends(s) ==
    \/ Makes(s) \/ AsksToStart(s) \/ Marks(s) \/ GivesUp(s) \/ SaysHowItRuns(s)
    \/ AsksToStop(s) \/ BeginsToRemove(s) \/ EndsRemoving(s) \/ SaysRemoved(s)
Obeys(s) == Starts(s) \/ Stopped(s)

GoesOn ==
    \/ \E s \in Services :
        \/ Looks(s) \/ Places(s) \/ Deletes(s) \/ Tends(s) \/ Obeys(s) \/ Listens(s)
        \/ \E word \in Words : Hears(s, word)
    \/ Retires \/ Answers(Kept, owed) \/ ReadsHalf \/ ReadsTheRest \/ Receives \/ ComesBack

Next ==
    \/ GoesOn /\ UNCHANGED wrong
    \/ wrong > 0 /\ GoesWrong /\ wrong' = IF Endless THEN wrong ELSE wrong - 1
    \/ Calms

\* The first time, nothing makes a service listen: it is given up then. One that has listened listens again. Nor does a
\* word on how it was have to arrive: "stopped" may never, or after the one that it runs.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_system(ComesBack) /\ WF_system(Answers(Kept, owed)) /\ WF_system(Receives)
    /\ \A s \in Services :
        /\ WF_system(Tends(s)) /\ WF_system(Obeys(s)) /\ WF_system(mark[s] = "listened" /\ Listens(s))
        /\ WF_system(~away /\ Hears(s, "running"))
        /\ WF_system(~away /\ (Hears(s, "failed") \/ Hears(s, "removed")))

-----------------------------------------------------------------------------
TypeOK ==
    /\ asked \in [Services -> {"none", "looked", "kept", "deleted"}]
    /\ row \in [Services -> {"none", "provisioning", "running", "stopped", "failed"}]
    /\ owed \subseteq Services /\ starts \subseteq Services /\ left \subseteq Services
    /\ listening \subseteq Services /\ ending \subseteq Services /\ wiped \subseteq Services
    /\ retired \in BOOLEAN /\ away \in BOOLEAN /\ wrong \in 0..Most
    /\ \A told_or_answer \in {told, answer} :
        /\ told_or_answer.run \subseteq Services /\ told_or_answer.gone \subseteq Services
        /\ told_or_answer.is \in BOOLEAN
    /\ said \in [Services -> SUBSET Words]
    /\ data \in [Services -> {"none", "part", "whole"}] /\ mark \in [Services -> {"none", "listened", "gaveup"}]
    /\ boxes \in [Services -> Nat]

OneOnAFolder == \A s \in Services : boxes[s] <= 1

\* Whatever the agent was told, and when.
KeepsDataOfWhatIsKept == \A s \in wiped : asked[s] = "deleted"

DeletedStaysDeleted == \A s \in Services : asked[s] = "deleted" => row[s] = "none"

ForgottenIsGone ==
    \A s \in Services : (asked[s] = "deleted" /\ s \notin owed /\ ~retired) => (boxes[s] = 0 /\ data[s] = "none")

NoneOnARetiredServer == retired => (Kept = {} /\ owed = {})

\* What was said to run was written down first, so it is never given up; what was said to have failed is not tried again.
SaidAsWritten ==
    \A s \in Services :
        /\ row[s] \in {"running", "stopped"} => mark[s] = "listened"
        /\ row[s] = "failed" => mark[s] = "gaveup"

\* An agent that was told nothing yet starts nothing, stops nothing and removes nothing.
ToldNothingItChangesNothing ==
    [][~told.is => (starts' \subseteq starts /\ ending' \subseteq ending /\ wiped' = wiped)]_vars

RunsOrHasFailed ==
    \A s \in Services : (wrong = 0 /\ s \in Kept) ~>
        (s \notin Kept \/ (row[s] = "running" /\ s \in listening) \/ (row[s] = "failed" /\ boxes[s] = 0))

DeletedIsForgotten ==
    \A s \in Services : (wrong = 0 /\ asked[s] = "deleted") ~>
        (retired \/ (s \notin owed /\ boxes[s] = 0 /\ data[s] = "none"))
=============================================================================
