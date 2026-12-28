---------------------------- MODULE AppTurnsClaims ----------------------------
(* What happens to the apps beside the turns of `AppTurns.tla`, and what   *)
(* must hold.                                                              *)
EXTENDS AppTurns

(***************************************************************************)
(* What else happens.                                                      *)
(***************************************************************************)

Crash(a) ==
    /\ crashes < Crashes
    /\ up[a] /\ at[a] \in {"-", "clear", "write", "put"}
    /\ crashes' = crashes + 1
    /\ run' = [run EXCEPT ![a] = None]
    /\ up' = [up EXCEPT ![a] = FALSE]
    /\ UNCHANGED <<own, turn, known, snapshot, said, kept, tables, housed, wrong>>

\* Its branch is deleted.
Unroute(a) ==
    /\ a \in Removed /\ launched[a] /\ routed[a]
    /\ routed' = [routed EXCEPT ![a] = FALSE]
    /\ UNCHANGED <<own, turn, process, known, snapshot, said, built, launched, asked, full, tables, housed, history>>

\* A removed preview's build goes once nothing runs from it. "deletes": also while somebody has a turn.
Delete(a) ==
    /\ ~routed[a] /\ built[a] /\ run[a] = None
    /\ \/ Mode = "deletes"
       \/ house = "-" /\ \A b \in Apps : doing[b] = "-"
    /\ built' = [built EXCEPT ![a] = FALSE]
    /\ record' = [record EXCEPT ![a] = None]
    /\ image' = [image EXCEPT ![a] = "none"]
    /\ UNCHANGED <<own, turn, process, known, said, routed, launched, asked, full, tables, housed, history>>

Works(a) ==
    \/ Pick(a) \/ Start(a) \/ Serves(a) \/ Claim(a) \/ Take(a) \/ Restore(a) \/ Clear(a)
    \/ Note(a) \/ LetGo(a) \/ Image(a) \/ Record(a) \/ Stop(a) \/ Write(a) \/ Put(a)

Next ==
    \/ \E a \in Apps :
        \/ Works(a) \/ Listens(a) \/ Fails(a)
        \/ Launch(a) \/ Visit(a) \/ Wake(a) \/ Freeze(a) \/ Fills(a) \/ Floor(a) \/ Restart(a)
        \/ Crash(a) \/ Unroute(a) \/ Delete(a)
    \/ Look \/ Acts \/ HouseKept

Safety == Init /\ [][Next]_vars

\* No fairness for an app that may never listen: neither that it does nor that its start fails, which takes a minute.
Spec ==
    /\ Safety
    /\ \A a \in Apps : WF_vars(Works(a)) /\ SF_vars(Wake(a)) /\ SF_vars(Floor(a)) /\ WF_vars(Restart(a))
    /\ \A a \in Listening : WF_vars(Listens(a))
    /\ WF_vars(Acts) /\ WF_vars(HouseKept)

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* The ports that are an app's: where its process is, where it wakes, and the one it is about to start on.
Has(a) == {run[a], record[a], own[a]} \ {None}

NoPortTwice == \A a, b \in Apps : a /= b => Has(a) \cap Has(b) = {}

\* A visitor of one app is never sent to another's process.
SentToItsOwn == \A a, b \in Apps : a /= b /\ table[a] /= None => table[a] /= run[b]

\* Once nobody has a turn and the house-keeping does not look, the router is told what the agent knows, no more and no less;
\* and an app that listens is told of, once what it listens on was seen.
TableIsNewest ==
    (house /= "looks" /\ \A a \in Apps : doing[a] = "-") => table = Told

ListeningIsTold ==
    (house /= "looks" /\ \A a \in Apps : doing[a] = "-") => \A a \in Apps : up[a] => table[a] = run[a]

\* An app the floor stopped runs no process, and its turn's own start is over before it is stopped.
StoppedStays == \A a \in Apps : stopped[a] => run[a] = None

\* A record is of a whole image, and a port is only restored from one.
RecordsAreWhole == \A a \in Apps : record[a] /= None => image[a] = "whole"

NothingWrong == wrong = {}

\* The house-keeping takes no frozen app's snapshot from it, or its next visitor would find it started afresh.
SnapshotsStay ==
    [][house = "looks" /\ house' /= "looks" =>
         \A a \in Apps : frozen[a] /\ routed[a] /\ record[a] /= None => record'[a] = record[a] /\ image'[a] = image[a]]_vars

\* An app that crashed is out of the table once the house-keeping has looked: the router holds its visitors.
CrashesAreSeen ==
    [][house = "looks" /\ house' /= "looks" =>
         \A a \in Apps \ (busy \cup seen) : doing[a] = "-" => table'[a] = None]_vars

\* A visitor of a frozen app is answered, whatever another app does.
WokenInTheEnd == \A a \in Listening : asked[a] ~> ~asked[a]

\* The floor stops an app, whatever another app does.
StoppedInTheEnd == \A a \in Listening : full[a] ~> ~full[a]
===============================================================================
