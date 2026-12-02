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
(*                                                                         *)
(* Every server and app is a team's (decision 0041). A server asks only    *)
(* about its own team's builds, and placement weighs only the app's team's *)
(* servers. The best place for an app is what the loads say, which move   *)
(* (a bounded number of times) as other apps come and go; a server chooses *)
(* itself only when the loads it read point at it, so two servers can both *)
(* choose themselves when the loads move between their reads.              *)
(*                                                                         *)
(* Teamless = TRUE weighs every team's servers; Unfiltered = TRUE has a    *)
(* server ask about every team's builds.                                   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,    \* servers whose agents ask for work
    Apps,       \* apps with builds waiting
    Builds,     \* builds queued per app at the start
    TeamOf,     \* TeamOf[x]: the team server or app x is
    Shifts,     \* how many times the loads may move
    Naive,
    Teamless,
    Unfiltered

VARIABLES
    placed,     \* placed[a]: the server app a is placed on, or None
    queued,     \* queued[a]: builds of a not claimed yet
    builtOn,    \* builtOn[a]: the servers that claimed a build of a
    chose,      \* chose[s]: the app s read as unplaced and chose itself for, or None
    best,       \* best[a]: the server the loads point at for unplaced app a
    shifted     \* how many times the loads have moved

vars == <<placed, queued, builtOn, chose, best, shifted>>

None == "none"

\* The servers placement weighs for app a: its team's, or every team's in the teamless version.
Candidates(a) == IF Teamless THEN Servers ELSE {s \in Servers : TeamOf[s] = TeamOf[a]}

\* Whether server s asks about app a's builds: its own team's, or every team's when unfiltered.
Asks(s, a) == Unfiltered \/ TeamOf[s] = TeamOf[a]

Init ==
    /\ placed = [a \in Apps |-> None]
    /\ queued = [a \in Apps |-> Builds]
    /\ builtOn = [a \in Apps |-> {}]
    /\ chose = [s \in Servers |-> None]
    /\ best \in {f \in [Apps -> Servers] : \A a \in Apps : f[a] \in Candidates(a)}
    /\ shifted = 0

\* Server s reads app a's placement. Placed on s: it claims a build. Unplaced: the loads it read point at s.
Read(s, a) ==
    /\ chose[s] = None
    /\ queued[a] > 0
    /\ Asks(s, a)
    /\ \/ /\ placed[a] = s
          /\ queued' = [queued EXCEPT ![a] = @ - 1]
          /\ builtOn' = [builtOn EXCEPT ![a] = @ \cup {s}]
          /\ UNCHANGED <<placed, chose, best, shifted>>
       \/ /\ placed[a] = None
          /\ best[a] = s
          /\ chose' = [chose EXCEPT ![s] = a]
          /\ UNCHANGED <<placed, queued, builtOn, best, shifted>>

\* The loads move: another app came or went, so the best place for an unplaced app is another of its
\* candidates. A server that read the loads before keeps the choice it made then.
Shift(a) ==
    /\ shifted < Shifts
    /\ placed[a] = None
    /\ \E t \in Candidates(a) \ {best[a]} : best' = [best EXCEPT ![a] = t]
    /\ shifted' = shifted + 1
    /\ UNCHANGED <<placed, queued, builtOn, chose>>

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
    /\ UNCHANGED <<best, shifted>>

\* Every build is claimed: a place to rest.
Done ==
    /\ \A a \in Apps : queued[a] = 0
    /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers, a \in Apps : Read(s, a)
    \/ \E s \in Servers : Record(s)
    \/ \E a \in Apps : Shift(a)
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
    /\ best \in [Apps -> Servers]
    /\ shifted \in 0..Shifts

\* One app runs on one server: every build of an app is claimed by the same server.
OneServerPerApp == \A a \in Apps : Cardinality(builtOn[a]) <= 1

\* And that server is the one the app is placed on.
BuiltWherePlaced == \A a \in Apps : builtOn[a] \subseteq {placed[a]}

\* An app is placed only on a server of its own team, so no other team's server builds it, nor holds its code
\* and variables.
PlacedInTeam == \A a \in Apps : placed[a] # None => TeamOf[placed[a]] = TeamOf[a]
BuiltInTeam == \A a \in Apps : \A s \in builtOn[a] : TeamOf[s] = TeamOf[a]

\* A placement, once made, stays: moving an app is the autoscaler's drain, not a race between agents.
PlacementStays == [][\A a \in Apps : placed[a] # None => placed'[a] = placed[a]]_vars

\* Every waiting build is claimed.
EveryBuildClaimed == <>[](\A a \in Apps : queued[a] = 0)
=============================================================================
