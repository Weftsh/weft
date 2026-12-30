-------------------------- MODULE ServiceFolders --------------------------
(***************************************************************************)
(* The two folders of a service that a restore starts anew: part of        *)
(* `ServiceOps`, whose steps say when each of these is taken. It stops, and*)
(* starts on a new folder with the checked backup in it, beside the one its*)
(* data is in. Once it listens the old folder is put aside and the new one *)
(* takes its place: two steps, and the agent may die between them. Nothing *)
(* but the folders' names says to the next one which of them holds the data*)
(* (`Holds`).                                                              *)
(*                                                                         *)
(* The flag is a naive version the checks must catch:                      *)
(*   Removes   the old folder is removed, and not put aside, before the new*)
(*             one takes its place                                         *)
(***************************************************************************)
LOCAL INSTANCE FiniteSets
LOCAL INSTANCE Naturals

CONSTANT Removes

VARIABLES
    was,      \* where the folder with the data the service had is: in its "place", put "aside", or "gone"
    next,     \* where the one it starts anew on is: "none", "beside" the place, or in its "place"
    filled,   \* how much of the backup that one holds: "nothing", "part", or the "whole", as the service listens on it
    upon,     \* the folders the service runs on
    took      \* the restore whose folder took the place last, 0 for none

folders == <<was, next, filled, upon, took>>

FoldersInit == was = "place" /\ next = "none" /\ filled = "nothing" /\ upon = {"old"} /\ took = 0

FoldersTypeOK ==
    /\ was \in {"place", "aside", "gone"}
    /\ next \in {"none", "beside", "place"}
    /\ filled \in {"nothing", "part", "whole"}
    /\ upon \subseteq {"old", "new"}
    /\ took \in Nat

\* There is one folder, and it is in its place.
Settled == was = "place" /\ next = "none"

MakesNew == next' = "beside" /\ filled' = "nothing" /\ UNCHANGED <<was, upon, took>>

StopsOld ==
    /\ next = "beside"
    /\ upon = {"old"}
    /\ upon' = {}
    /\ UNCHANGED <<was, next, filled, took>>

StartsOnNew ==
    /\ next = "beside"
    /\ filled = "nothing"
    /\ upon = {}
    /\ upon' = {"new"}
    /\ filled' = "part"
    /\ UNCHANGED <<was, next, took>>

Listens ==
    /\ upon = {"new"}
    /\ filled = "part"
    /\ filled' = "whole"
    /\ UNCHANGED <<was, next, upon, took>>

PutsAside ==
    /\ upon = {"new"}
    /\ filled = "whole"
    /\ was = "place"
    /\ was' = IF Removes THEN "gone" ELSE "aside"
    /\ UNCHANGED <<next, filled, upon, took>>

TakesThePlace ==
    /\ upon = {"new"}
    /\ next = "beside"
    /\ was # "place"
    /\ next' = "place"
    /\ UNCHANGED <<was, filled, upon, took>>

Forward == StopsOld \/ StartsOnNew \/ Listens \/ PutsAside \/ TakesThePlace

\* The old folder is removed, and restore `w` is done. The new one is the service's data now.
Finishes(w) ==
    /\ next = "place"
    /\ was' = "place"
    /\ next' = "none"
    /\ filled' = "nothing"
    /\ upon' = {"old"}
    /\ took' = w

\* It does not listen in time, its work is over, or another agent finds it: the service stops, the old folder is put back
\* where it is aside, and only then the new one goes.
StopsNew ==
    /\ next = "beside"
    /\ upon = {"new"}
    /\ upon' = {}
    /\ UNCHANGED <<was, next, filled, took>>

PutsBack ==
    /\ next = "beside"
    /\ upon = {}
    /\ was = "aside"
    /\ was' = "place"
    /\ UNCHANGED <<next, filled, upon, took>>

RemovesNew ==
    /\ next = "beside"
    /\ upon # {"new"}
    /\ was = "place"
    /\ next' = "none"
    /\ filled' = "nothing"
    /\ UNCHANGED <<was, upon, took>>

Back == StopsNew \/ PutsBack \/ RemovesNew

\* The service is started where it does not run: not while there are two folders.
Starts ==
    /\ Settled
    /\ upon = {}
    /\ upon' = {"old"}
    /\ UNCHANGED <<was, next, filled, took>>

\* Which folder holds the data, by their names alone: the old one, also where it is aside, until the new one is in its
\* place. An agent that starts at any point goes by this, and the one it names is there and whole.
Holds == IF next = "place" THEN "new" ELSE "old"
OneIsWhole == IF Holds = "new" THEN filled = "whole" ELSE was # "gone"

\* The service never runs on both, and never on one that is not there.
OnOneFolder == Cardinality(upon) <= 1 /\ (upon = {"new"} => next # "none") /\ (upon = {"old"} => was = "place")
=============================================================================
