---------------------------- MODULE Placement ----------------------------
(***************************************************************************)
(* Apps placed on servers as agents ask for work                            *)
(* (crates/application/src/placing.rs, weft_domain::place).                 *)
(*                                                                         *)
(* An app (a project's production, or its previews) has builds waiting.    *)
(* An agent asking for work reads where the app is placed. For an unplaced *)
(* app it works out the best server from the loads it read, which may have *)
(* changed since another agent read them, so the choice is abstracted: any *)
(* server. If it chose itself it records the placement, then claims a     *)
(* build only if the app is placed on itself. The record is a compare-and- *)
(* set: it takes effect only if the app is still unplaced, and the agent    *)
(* acts on whichever placement won.                                        *)
(*                                                                         *)
(* Naive = TRUE records with a plain write and acts on its own choice.      *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,    \* servers whose agents ask for work
    Apps,       \* apps with builds waiting
    Builds,     \* builds queued per app at the start
    Naive

VARIABLES
    placed,     \* placed[a]: the server app a is placed on, or None
    queued,     \* queued[a]: builds of a not claimed yet
    builtOn,    \* builtOn[a]: the servers that claimed a build of a
    chose       \* chose[s]: the app s read as unplaced and chose itself for, or None

vars == <<placed, queued, builtOn, chose>>

None == "none"

Init ==
    /\ placed = [a \in Apps |-> None]
    /\ queued = [a \in Apps |-> Builds]
    /\ builtOn = [a \in Apps |-> {}]
    /\ chose = [s \in Servers |-> None]

\* Server s reads app a's placement. Placed on s: it claims a build. Unplaced: the loads it read point at s.
Read(s, a) ==
    /\ chose[s] = None
    /\ queued[a] > 0
    /\ \/ /\ placed[a] = s
          /\ queued' = [queued EXCEPT ![a] = @ - 1]
          /\ builtOn' = [builtOn EXCEPT ![a] = @ \cup {s}]
          /\ UNCHANGED <<placed, chose>>
       \/ /\ placed[a] = None
          /\ chose' = [chose EXCEPT ![s] = a]
          /\ UNCHANGED <<placed, queued, builtOn>>

\* The loads another server read point elsewhere: s leaves the app alone this time.
Pass(s, a) ==
    /\ chose[s] = None
    /\ placed[a] = None
    /\ UNCHANGED vars

\* s records itself as the app's server, then claims a build if the app is placed on s.
Record(s) ==
    /\ chose[s] # None
    /\ LET a == chose[s]
           won == IF Naive \/ placed[a] = None THEN s ELSE placed[a]
       IN /\ placed' = [placed EXCEPT ![a] = won]
          /\ IF won = s /\ queued[a] > 0
             THEN /\ queued' = [queued EXCEPT ![a] = @ - 1]
                  /\ builtOn' = [builtOn EXCEPT ![a] = @ \cup {s}]
             ELSE UNCHANGED <<queued, builtOn>>
    /\ chose' = [chose EXCEPT ![s] = None]

\* Every build is claimed: a place to rest.
Done ==
    /\ \A a \in Apps : queued[a] = 0
    /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers, a \in Apps : Read(s, a) \/ Pass(s, a)
    \/ \E s \in Servers : Record(s)
    \/ Done

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A s \in Servers : WF_vars(Record(s))
    /\ \A s \in Servers, a \in Apps : WF_vars(Read(s, a))

-----------------------------------------------------------------------------
TypeOK ==
    /\ placed \in [Apps -> Servers \cup {None}]
    /\ queued \in [Apps -> 0..Builds]
    /\ builtOn \in [Apps -> SUBSET Servers]
    /\ chose \in [Servers -> Apps \cup {None}]

\* One app runs on one server: every build of an app is claimed by the same server.
OneServerPerApp == \A a \in Apps : Cardinality(builtOn[a]) <= 1

\* And that server is the one the app is placed on.
BuiltWherePlaced == \A a \in Apps : builtOn[a] \subseteq {placed[a]}

\* A placement, once made, stays: moving an app is the autoscaler's drain, not a race between agents.
PlacementStays == [][\A a \in Apps : placed[a] # None => placed'[a] = placed[a]]_vars

\* Every waiting build is claimed.
EveryBuildClaimed == <>[](\A a \in Apps : queued[a] = 0)
=============================================================================
