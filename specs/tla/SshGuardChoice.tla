--------------------------- MODULE SshGuardChoice ---------------------------
(***************************************************************************)
(* Root turns the block on SSH guessing on or off (decision 2042): the    *)
(* command `weft-ssh-guard` writes the choice and waits for the runtime    *)
(* service's report, which that service leaves after each look.            *)
(*                                                                         *)
(* Several people may run the command at once, the service may be stopped  *)
(* between any two of its steps, and the firewall may refuse. A report    *)
(* stays where it is meanwhile, and says what was so when it was written.  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Runs,       \* the runs of the command
    MaxTime,    \* the clock stands still there; more steps than one go by at each of its times
    MaxWrong,   \* how often the service is stopped or the firewall refuses, at most
    OwnDraft,   \* each run writes the new file under a name of its own, before it takes the old one's place
    Believes,   \* which reports a run believes: "newer", "same" (or as old), "began" (since it began), "any"
    TableFirst  \* the service reports what it did, not what it is about to do

VARIABLES
    now,        \* the clock
    file,       \* what the choice file holds
    drafts,     \* the new files that are to take its place, by name
    asks,       \* the word of each run
    at,         \* where each run is
    since,      \* the time after which a run believes a report
    table,      \* the firewall table that blocks is there
    report,     \* the service's report
    service,    \* where the service is in its look
    read,       \* the word and the time of that look
    sees,       \* of whom that look has read the choice, or one that came after it
    worked,     \* whether such a look put the word of each run to work: what no rule reads
    wrong       \* how often either was so

command == <<file, drafts, asks, at, since>>
serving == <<table, report, service, read, sees, worked, wrong>>
vars == <<now, command, serving>>

Words == {"on", "off"}
Draft(r) == IF OwnDraft THEN r ELSE "shared"
Drafts == {Draft(r) : r \in Runs}
NoReport == [says |-> "nothing", at |-> 0]
NoLook == [word |-> "off", at |-> 0, done |-> FALSE]

\* A connected server whose root said nothing is off; what is neither word is off too.
Follows(text) == IF text = "on" THEN "on" ELSE "off"

TypeOK ==
    /\ now \in 0..MaxTime
    /\ file \in Words \cup {"none", "empty"}
    /\ drafts \in [Drafts -> Words \cup {"none", "empty"}]
    /\ asks \in [Runs -> Words]
    /\ at \in [Runs -> {"none", "opens", "fills", "renames", "stamps", "waits", "said", "late", "failed"}]
    /\ since \in [Runs -> 0..MaxTime]
    /\ table \in BOOLEAN
    /\ report \in [says : Words \cup {"nothing"}, at : 0..MaxTime]
    /\ service \in {"stopped", "idle", "reads", "follows", "reports"}
    /\ read \in [word : Words, at : 0..MaxTime, done : BOOLEAN]
    /\ sees \in SUBSET Runs
    /\ worked \in [Runs -> BOOLEAN]
    /\ wrong \in 0..MaxWrong

\* What the service and the runs before these left may be any of the two, each with the report that says so.
Init ==
    /\ now = 0
    /\ file \in {"none", "on", "off"}
    /\ drafts = [d \in Drafts |-> "none"]
    /\ asks \in [Runs -> Words]
    /\ at = [r \in Runs |-> "none"]
    /\ since = [r \in Runs |-> 0]
    /\ table = (file = "on")
    /\ report \in {NoReport, [says |-> Follows(file), at |-> 0]}
    /\ service = "stopped"
    /\ read = NoLook
    /\ sees = {}
    /\ worked = [r \in Runs |-> FALSE]
    /\ wrong = 0

Tick == now < MaxTime /\ now' = now + 1 /\ UNCHANGED <<command, serving>>

-----------------------------------------------------------------------------
Goes(r, from, to) == at[r] = from /\ at' = [at EXCEPT ![r] = to]

\* A file that holds the word already is left as it is: the service would take one written again for a new choice.
Begin(r) ==
    /\ Goes(r, "none", IF file = asks[r] THEN "stamps" ELSE "opens")
    /\ since' = IF Believes = "began" THEN [since EXCEPT ![r] = now] ELSE since
    /\ UNCHANGED <<now, file, drafts, asks, serving>>

\* Opened to be written, a file is empty.
Open(r) ==
    /\ Goes(r, "opens", "fills")
    /\ drafts' = [drafts EXCEPT ![Draft(r)] = "empty"]
    /\ UNCHANGED <<now, file, asks, since, serving>>

\* What was opened is written to wherever it is now: another run may have put it in the choice's place.
Fill(r) ==
    /\ Goes(r, "fills", "renames")
    /\ IF drafts[Draft(r)] = "none"
       THEN file' = asks[r] /\ UNCHANGED drafts
       ELSE drafts' = [drafts EXCEPT ![Draft(r)] = asks[r]] /\ UNCHANGED file
    /\ UNCHANGED <<now, asks, since, serving>>

Rename(r) ==
    /\ Goes(r, "renames", IF drafts[Draft(r)] = "none" THEN "failed" ELSE "stamps")
    /\ IF drafts[Draft(r)] = "none" THEN UNCHANGED file ELSE file' = drafts[Draft(r)]
    /\ drafts' = [drafts EXCEPT ![Draft(r)] = "none"]
    /\ UNCHANGED <<now, asks, since, serving>>

\* The choice is in its place: only from here on does a look read it.
Stamp(r) ==
    /\ Goes(r, "stamps", "waits")
    /\ since' = IF Believes = "began" THEN since ELSE [since EXCEPT ![r] = now]
    /\ UNCHANGED <<now, file, drafts, asks, serving>>

IsNew(r) ==
    CASE Believes = "newer" -> report.at > since[r]
      [] Believes \in {"same", "began"} -> report.at >= since[r]
      [] Believes = "any" -> TRUE

Believe(r) ==
    /\ report.says = asks[r]
    /\ IsNew(r)
    /\ Goes(r, "waits", "said")
    /\ since' = [since EXCEPT ![r] = 0]
    /\ UNCHANGED <<now, file, drafts, asks, serving>>

\* Fifteen seconds are over, however far everybody else came in them.
GiveUp(r) ==
    /\ Goes(r, "waits", "late")
    /\ since' = [since EXCEPT ![r] = 0]
    /\ UNCHANGED <<now, file, drafts, asks, serving>>

-----------------------------------------------------------------------------
StartService ==
    /\ service = "stopped"
    /\ service' = "idle"
    /\ UNCHANGED <<now, command, table, report, read, sees, worked, wrong>>

StopService ==
    /\ service # "stopped"
    /\ wrong < MaxWrong
    /\ wrong' = wrong + 1
    /\ service' = "stopped"
    /\ read' = NoLook
    /\ sees' = {}
    /\ UNCHANGED <<now, command, table, report, worked>>

\* A look has the time it began at, before it reads the choice.
Clock ==
    /\ service = "idle"
    /\ service' = "reads"
    /\ read' = [read EXCEPT !.at = now]
    /\ UNCHANGED <<now, command, table, report, sees, worked, wrong>>

InPlace == {r \in Runs : at[r] \in {"stamps", "waits"}}

Read ==
    /\ service = "reads"
    /\ service' = IF TableFirst THEN "follows" ELSE "reports"
    /\ read' = [read EXCEPT !.word = Follows(file), !.done = ~TableFirst]
    /\ sees' = InPlace
    /\ UNCHANGED <<now, command, table, report, worked, wrong>>

AfterTable == IF TableFirst THEN "reports" ELSE "idle"

Follow ==
    /\ service = "follows"
    /\ service' = AfterTable
    /\ table' = (read.word = "on")
    /\ worked' = [r \in Runs |-> worked[r] \/ (r \in sees /\ read.word = asks[r])]
    /\ read' = [read EXCEPT !.done = TRUE]
    /\ UNCHANGED <<now, command, report, sees, wrong>>

\* The table is left as it was.
Refuse ==
    /\ service = "follows"
    /\ wrong < MaxWrong
    /\ wrong' = wrong + 1
    /\ service' = AfterTable
    /\ read' = [read EXCEPT !.done = FALSE]
    /\ UNCHANGED <<now, command, table, report, sees, worked>>

\* Where what was read is not at work, there is no report.
Report ==
    /\ service = "reports"
    /\ service' = IF TableFirst THEN "idle" ELSE "follows"
    /\ report' = IF read.done THEN [says |-> read.word, at |-> read.at] ELSE NoReport
    /\ read' = IF TableFirst THEN NoLook ELSE read
    /\ sees' = IF TableFirst THEN {} ELSE sees
    /\ UNCHANGED <<now, command, table, worked, wrong>>

-----------------------------------------------------------------------------
Acts(r) == Open(r) \/ Fill(r) \/ Rename(r) \/ Stamp(r) \/ Believe(r) \/ GiveUp(r)
Serves == StartService \/ Clock \/ Read \/ Follow \/ Report

Next ==
    \/ Tick
    \/ \E r \in Runs : Begin(r) \/ Acts(r)
    \/ Serves \/ StopService \/ Refuse

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A r \in Runs : WF_vars(Acts(r))
    /\ WF_vars(Serves)

-----------------------------------------------------------------------------
\* A run says that its word is at work only once a look that read its choice, or a later one, had put that word to work.
SaysOnlyWhatWorked == \A r \in Runs : at[r] = "said" => worked[r]

\* Whoever reads the choice finds a whole one.
IsWhole == file \in Words \cup {"none"}

\* Once a run waits for the service, its own word has been in the file.
WritesItsWord == [][\A r \in Runs : at[r] # "stamps" /\ at'[r] = "stamps" => file' = asks[r]]_vars

\* No run fails because another is under way.
NoneFails == \A r \in Runs : at[r] # "failed"

\* Every run comes to an end.
EachEnds == \A r \in Runs : at[r] \in {"opens", "stamps"} ~> at[r] \in {"said", "late", "failed"}

\* In the end the table is as the last choice says, and stays so.
IsFollowed == <>[](table = (file = "on"))
=============================================================================
