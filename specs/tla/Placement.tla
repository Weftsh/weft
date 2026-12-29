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
(* itself only when the loads it read point at it, or at a server that is  *)
(* at work (decision 0247), so two servers can both choose themselves when *)
(* the loads move, or a server goes to work, between their reads.          *)
(*                                                                         *)
(* A server is at work from the claim of a build until it ends it, and     *)
(* asks for nothing meanwhile. A server in Ends ends each of its jobs; any *)
(* other may be at one for ever. A claim places one new app at most, and   *)
(* takes that app's build: placing and claiming are one step here, so the  *)
(* code must hand out no other job in the claim that placed an app.        *)
(*                                                                         *)
(* Teamless = TRUE weighs every team's servers; Unfiltered = TRUE has a    *)
(* server ask about every team's builds. Blind = TRUE chooses without      *)
(* asking who is at work; PlacesAll = TRUE places every waiting app the    *)
(* server that asks may take, though it builds only one of them.           *)
(*                                                                         *)
(* A server has room for so many (Cap). An app takes one place of it, and a *)
(* marketplace service one: a person provisions it on a server of the      *)
(* team's, in one step with the look for room, and may delete it. The loads *)
(* show a server without room as such, and the record looks again: with    *)
(* none left by then, the app stays unplaced and is chosen for again.      *)
(* Uncounted = TRUE leaves what services hold out of what is taken.        *)
(*                                                                         *)
(* Left out: that apps differ in size, that production goes beside its own *)
(* previews where no server has room (place_regardless), and               *)
(* a server that hands its builds over (BuildServers.tla): it holds no job *)
(* while they are made elsewhere, so here it is a server not at work.      *)
(* Which of the servers not at work comes first is left open: the loads may *)
(* point at any of them, and when the one they point at is at work, any of *)
(* the others may take the app. So a finer order in the code stays within  *)
(* the model.                                                              *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,    \* servers whose agents ask for work
    Apps,       \* apps with builds waiting
    Services,   \* marketplace services people provision
    Cap,        \* how many of those two a server has room for
    Builds,     \* builds queued per app at the start
    TeamOf,     \* TeamOf[x]: the team server, app or service x is
    Shifts,     \* how many times the loads may move
    Ends,       \* the servers whose jobs always end
    Naive,
    Teamless,
    Unfiltered,
    Blind,
    PlacesAll,
    Uncounted

VARIABLES
    placed,     \* placed[a]: the server app a is placed on, or None
    queued,     \* queued[a]: builds of a not claimed yet
    builtOn,    \* builtOn[a]: the servers that claimed a build of a
    chose,      \* chose[s]: the app s read as unplaced and chose itself for, or None
    best,       \* best[a]: the server the loads point at for unplaced app a
    shifted,    \* how many times the loads have moved
    atWork,     \* the servers that hold a job
    holds       \* holds[v]: the server service v holds memory on, None before it is provisioned, Deleted after

vars == <<placed, queued, builtOn, chose, best, shifted, atWork, holds>>

None == "none"
Deleted == "deleted"

\* What is on server s: the apps placed there and the services provisioned there.
AppsOn(s) == Cardinality({a \in Apps : placed[a] = s})
ServicesOn(s) == Cardinality({v \in Services : holds[v] = s})

\* Whether the store finds room for one more on s.
HasRoom(s) == AppsOn(s) + (IF Uncounted THEN 0 ELSE ServicesOn(s)) < Cap

\* The servers placement weighs for app a: its team's, or every team's in the teamless version.
Candidates(a) == IF Teamless THEN Servers ELSE {s \in Servers : TeamOf[s] = TeamOf[a]}

\* Whether server s asks about app a's builds: its own team's, or every team's when unfiltered.
Asks(s, a) == Unfiltered \/ TeamOf[s] = TeamOf[a]

\* Whether server s, which has room, may take unplaced app a: the loads point at s, or at a server that is at work or
\* full.
MayTake(s, a) ==
    /\ placed[a] = None
    /\ Asks(s, a)
    /\ HasRoom(s)
    /\ \/ best[a] = s
       \/ ~Blind /\ s \in Candidates(a) /\ best[a] \in atWork
       \/ s \in Candidates(a) /\ ~HasRoom(best[a])

Init ==
    /\ placed = [a \in Apps |-> None]
    /\ queued = [a \in Apps |-> Builds]
    /\ builtOn = [a \in Apps |-> {}]
    /\ chose = [s \in Servers |-> None]
    /\ best \in {f \in [Apps -> Servers] : \A a \in Apps : f[a] \in Candidates(a)}
    /\ shifted = 0
    /\ atWork = {}
    /\ holds = [v \in Services |-> None]

\* Server s, not at work, reads app a's placement. Placed on s: it claims a build. Unplaced: it chooses itself if
\* it may take the app.
Read(s, a) ==
    /\ s \notin atWork
    /\ chose[s] = None
    /\ queued[a] > 0
    /\ Asks(s, a)
    /\ \/ /\ placed[a] = s
          /\ queued' = [queued EXCEPT ![a] = @ - 1]
          /\ builtOn' = [builtOn EXCEPT ![a] = @ \cup {s}]
          /\ atWork' = atWork \cup {s}
          /\ UNCHANGED <<placed, chose, best, shifted, holds>>
       \/ /\ MayTake(s, a)
          /\ chose' = [chose EXCEPT ![s] = a]
          /\ UNCHANGED <<placed, queued, builtOn, best, shifted, atWork, holds>>

\* The loads move: another app came or went, so the best place for an unplaced app is another of its
\* candidates. A server that read the loads before keeps the choice it made then.
Shift(a) ==
    /\ shifted < Shifts
    /\ placed[a] = None
    /\ \E t \in Candidates(a) \ {best[a]} : best' = [best EXCEPT ![a] = t]
    /\ shifted' = shifted + 1
    /\ UNCHANGED <<placed, queued, builtOn, chose, atWork, holds>>

\* s records itself as the app's server if it still has room, then claims a build if the app is placed on s. When it
\* places all, it records itself for every other app it may take as well, and claims a build of none of those.
Record(s) ==
    /\ chose[s] # None
    /\ LET a == chose[s]
           won == IF (Naive \/ placed[a] = None) /\ HasRoom(s) THEN s ELSE placed[a]
           others == IF PlacesAll THEN {b \in Apps \ {a} : MayTake(s, b)} ELSE {}
       IN /\ placed' = [b \in Apps |-> IF b = a THEN won ELSE IF b \in others THEN s ELSE placed[b]]
          /\ IF won = s /\ queued[a] > 0
             THEN /\ queued' = [queued EXCEPT ![a] = @ - 1]
                  /\ builtOn' = [builtOn EXCEPT ![a] = @ \cup {s}]
                  /\ atWork' = atWork \cup {s}
             ELSE UNCHANGED <<queued, builtOn, atWork>>
    /\ chose' = [chose EXCEPT ![s] = None]
    /\ UNCHANGED <<best, shifted, holds>>

\* s ends its job, and asks for work again.
End(s) ==
    /\ s \in atWork
    /\ atWork' = atWork \ {s}
    /\ UNCHANGED <<placed, queued, builtOn, chose, best, shifted, holds>>

\* A person provisions service v on s, a server of its team's with room: the look and the write are one step.
Provision(v, s) ==
    /\ holds[v] = None
    /\ TeamOf[s] = TeamOf[v]
    /\ HasRoom(s)
    /\ holds' = [holds EXCEPT ![v] = s]
    /\ UNCHANGED <<placed, queued, builtOn, chose, best, shifted, atWork>>

\* A person deletes it, and what it held is free.
Delete(v) ==
    /\ holds[v] \in Servers
    /\ holds' = [holds EXCEPT ![v] = Deleted]
    /\ UNCHANGED <<placed, queued, builtOn, chose, best, shifted, atWork>>

\* Every build is claimed: a place to rest.
Done ==
    /\ \A a \in Apps : queued[a] = 0
    /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers, a \in Apps : Read(s, a)
    \/ \E s \in Servers : Record(s) \/ End(s)
    \/ \E a \in Apps : Shift(a)
    \/ \E v \in Services : Delete(v) \/ \E s \in Servers : Provision(v, s)
    \/ Done

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A s \in Servers : WF_vars(Record(s))
    /\ \A s \in Servers, a \in Apps : WF_vars(Read(s, a))
    /\ \A s \in Ends : WF_vars(End(s))

-----------------------------------------------------------------------------
TypeOK ==
    /\ placed \in [Apps -> Servers \cup {None}]
    /\ queued \in [Apps -> 0..Builds]
    /\ builtOn \in [Apps -> SUBSET Servers]
    /\ chose \in [Servers -> Apps \cup {None}]
    /\ best \in [Apps -> Servers]
    /\ shifted \in 0..Shifts
    /\ atWork \subseteq Servers
    /\ holds \in [Services -> Servers \cup {None, Deleted}]

\* One app runs on one server: every build of an app is claimed by the same server.
OneServerPerApp == \A a \in Apps : Cardinality(builtOn[a]) <= 1

\* And that server is the one the app is placed on.
BuiltWherePlaced == \A a \in Apps : builtOn[a] \subseteq {placed[a]}

\* An app is placed only on a server of its own team, so no other team's server builds it, nor holds its code
\* and variables.
PlacedInTeam == \A a \in Apps : placed[a] # None => TeamOf[placed[a]] = TeamOf[a]
BuiltInTeam == \A a \in Apps : \A s \in builtOn[a] : TeamOf[s] = TeamOf[a]

\* No server is given away past its memory: what its services hold is taken there as what its apps do.
RoomKept == \A s \in Servers : AppsOn(s) + ServicesOn(s) <= Cap

\* A service is only on a server of its own team.
ServiceInTeam == \A v \in Services : holds[v] \in Servers => TeamOf[holds[v]] = TeamOf[v]

\* A placement, once made, stays: moving an app is the autoscaler's drain, not a race between agents.
PlacementStays == [][\A a \in Apps : placed[a] # None => placed'[a] = placed[a]]_vars

\* Every waiting build is claimed. Only where every server's jobs end: an app's second build waits for its server.
EveryBuildClaimed == <>[](\A a \in Apps : queued[a] = 0)

\* Every app has had a build claimed, whichever servers stay at work. More than being placed: an app can be placed
\* on a server at work and never be built.
EveryAppBuilt == \A a \in Apps : <>(builtOn[a] # {})
=============================================================================
