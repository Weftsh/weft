---------------------------- MODULE SharedMoves ----------------------------
(***************************************************************************)
(* Two apps of one revision leaving a server (decision 0071;               *)
(* bins/agent/src/moves.rs, moved.rs). A preview promoted to production is *)
(* one revision with two placements, production's and the previews', each  *)
(* moved by a move of its own while the other stays or follows. Moves.tla  *)
(* has the steps of one move whose app nothing else runs. A server runs a  *)
(* revision once, whatever routes name it: its web process, its workers.   *)
(*                                                                         *)
(* Both start on A. Production, the previews or both leave for B, in       *)
(* either order, one at a time until it runs there. A's agent sees of a    *)
(* route only its own part, and A's router reads each table a moment after *)
(* the agent. The process may crash at any point. A cancelled move, a dead *)
(* server and the resolvers are Moves.tla's.                               *)
(*                                                                         *)
(* "Stopped", which lets the control plane place the leaving app on B,     *)
(* means here that A answers no visitor of it any more:                    *)
(*   - nothing else on A runs the revision: the router sends it nothing    *)
(*     and nothing of it runs, as in Moves.tla;                            *)
(*   - another route of it still runs on A: the process is that route's    *)
(*     now and stays, started again when it crashes, and the router has    *)
(*     said that it holds this move's requests.                            *)
(*                                                                         *)
(* A request that A's router matched to an app before it read the table    *)
(* that holds it, and has yet to send on, is no part of the model: it is   *)
(* finished on A, by the process the other route keeps. That is the same   *)
(* revision as B's, and answers it once, as it does one already in flight. *)
(* The router names the revision until such a request is sent (`routed`),  *)
(* so the last app to leave does wait for it.                              *)
(*                                                                         *)
(* Each flag is a version the checks must catch:                           *)
(*   Keyed   a part is taken for the whole revision's: it is not run while *)
(*           any route of it is moving away or here, and is stopped only   *)
(*           once the router sends the revision nothing (before 22         *)
(*           December 2026)                                                *)
(*   Hasty   where another route keeps the process, "stopped" is said      *)
(*           without the router's word                                     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS MaxCrashes, Keyed, Hasty

Apps == {"production", "previews"}
A == "A"
B == "B"
Servers == {A, B}

VARIABLES
    leaves,     \* the apps that are to leave A: a drain takes both, the autoscaler's relief one
    place,      \* place[x]: the server x is placed on
    phase,      \* phase[x]: its move's phase, as in Moves.tla
    reported,   \* reported[x]: A's agent has said it stopped x
    live,       \* the servers a process of the revision runs on
    router,     \* router[x]: what A's router does with x's requests: "serve", "hold" or "forward"
    waiting,    \* waiting[x]: a visitor of x waits at A's router
    crashes

vars == <<leaves, place, phase, reported, live, router, waiting, crashes>>

TypeOK ==
    /\ leaves \subseteq Apps
    /\ place \in [Apps -> Servers]
    /\ phase \in [Apps -> {"none", "booked", "staged", "switched", "started", "done"}]
    /\ reported \in [Apps -> BOOLEAN]
    /\ live \subseteq Servers
    /\ router \in [Apps -> {"serve", "hold", "forward"}]
    /\ waiting \in [Apps -> BOOLEAN]
    /\ crashes \in 0..MaxCrashes

Init ==
    /\ leaves \in (SUBSET Apps) \ {{}}
    /\ place = [x \in Apps |-> A]
    /\ phase = [x \in Apps |-> "none"]
    /\ reported = [x \in Apps |-> FALSE]
    /\ live = {A}
    /\ router = [x \in Apps |-> "serve"]
    /\ waiting = [x \in Apps |-> FALSE]
    /\ crashes = 0

(* ---- a server's part in each route, as its table says it ---- *)

\* "here": placed here and not handed over, arrived here included. "none": its table has no route of x.
Part(x, s) ==
    IF s = A
    THEN CASE phase[x] \in {"none", "booked"} -> "here"
           [] phase[x] = "staged" -> "leaving"
           [] phase[x] \in {"switched", "started"} -> "forwarding"
           [] OTHER -> "none"
    ELSE CASE phase[x] = "none" -> "none"
           [] phase[x] \in {"booked", "staged"} -> "arriving"
           [] OTHER -> "here"

RunsHere(s) == \E x \in Apps : Part(x, s) = "here"
Moving(s) == \E x \in Apps : Part(x, s) \in {"leaving", "forwarding", "arriving"}

\* Whether s's agent is to run the revision.
Wanted(s) == RunsHere(s) /\ (Keyed => ~Moving(s))

\* Whether s's router may still send the revision a request.
Sends(s) == \E x \in Apps : IF s = A THEN router[x] = "serve" ELSE Part(x, B) = "here"

(* ---- the control plane: one app off A at a time, until it runs on B ---- *)

Book(x) ==
    /\ x \in leaves /\ phase[x] = "none"
    /\ \A y \in Apps : phase[y] \in {"none", "started", "done"}
    /\ phase' = [phase EXCEPT ![x] = "booked"]
    /\ UNCHANGED <<leaves, place, reported, live, router, waiting, crashes>>

\* B has the build.
Stage(x) ==
    /\ phase[x] = "booked"
    /\ phase' = [phase EXCEPT ![x] = "staged"]
    /\ UNCHANGED <<leaves, place, reported, live, router, waiting, crashes>>

Switch(x) ==
    /\ phase[x] = "staged" /\ reported[x]
    /\ phase' = [phase EXCEPT ![x] = "switched"]
    /\ place' = [place EXCEPT ![x] = B]
    /\ UNCHANGED <<leaves, reported, live, router, waiting, crashes>>

Running(x) ==
    /\ phase[x] = "switched" /\ B \in live
    /\ phase' = [phase EXCEPT ![x] = "started"]
    /\ UNCHANGED <<leaves, place, reported, live, router, waiting, crashes>>

End(x) ==
    /\ phase[x] = "started" /\ router[x] = "forward" /\ ~waiting[x]
    /\ phase' = [phase EXCEPT ![x] = "done"]
    /\ UNCHANGED <<leaves, place, reported, live, router, waiting, crashes>>

(* ---- the servers ---- *)

\* A's router reads the newest table.
Reads(x) ==
    LET now == CASE Part(x, A) = "here" -> "serve" [] Part(x, A) = "leaving" -> "hold" [] OTHER -> "forward"
    IN  /\ router[x] # now
        /\ router' = [router EXCEPT ![x] = now]
        /\ UNCHANGED <<leaves, place, phase, reported, live, waiting, crashes>>

Start(s) ==
    /\ Wanted(s) /\ s \notin live
    /\ live' = live \cup {s}
    /\ UNCHANGED <<leaves, place, phase, reported, router, waiting, crashes>>

Stop(s) ==
    /\ ~Wanted(s) /\ s \in live /\ ~Sends(s)
    /\ live' = live \ {s}
    /\ UNCHANGED <<leaves, place, phase, reported, router, waiting, crashes>>

Crash(s) ==
    /\ s \in live /\ crashes < MaxCrashes
    /\ live' = live \ {s} /\ crashes' = crashes + 1
    /\ UNCHANGED <<leaves, place, phase, reported, router, waiting>>

Report(x) ==
    /\ phase[x] = "staged" /\ ~reported[x]
    /\ IF RunsHere(A) /\ ~Keyed
       THEN router[x] = "hold" \/ Hasty
       ELSE A \notin live /\ ~Sends(A)
    /\ reported' = [reported EXCEPT ![x] = TRUE]
    /\ UNCHANGED <<leaves, place, phase, live, router, waiting, crashes>>

(* ---- visitors who come to A ---- *)

Arrive(x) ==
    /\ ~waiting[x] /\ phase[x] # "done"
    /\ waiting' = [waiting EXCEPT ![x] = TRUE]
    /\ UNCHANGED <<leaves, place, phase, reported, live, router, crashes>>

\* By A's process or, sent on, by B's.
Answer(x) ==
    /\ waiting[x]
    /\ (router[x] = "serve" /\ A \in live) \/ (router[x] = "forward" /\ B \in live)
    /\ waiting' = [waiting EXCEPT ![x] = FALSE]
    /\ UNCHANGED <<leaves, place, phase, reported, live, router, crashes>>

\* Every app that was to leave has, and nobody waits: a place to rest.
Rest ==
    /\ \A x \in Apps : phase[x] = (IF x \in leaves THEN "done" ELSE "none")
    /\ UNCHANGED vars

Next ==
    \/ \E x \in Apps : \/ Book(x) \/ Stage(x) \/ Switch(x) \/ Running(x) \/ End(x)
                       \/ Reads(x) \/ Report(x) \/ Arrive(x) \/ Answer(x)
    \/ \E s \in Servers : Start(s) \/ Stop(s) \/ Crash(s)
    \/ Rest

\* Everything but a crash and a visitor's arrival is done once it can be.
Fairness ==
    /\ \A x \in Apps : /\ WF_vars(Book(x)) /\ WF_vars(Stage(x)) /\ WF_vars(Switch(x)) /\ WF_vars(Running(x))
                       /\ SF_vars(End(x)) /\ WF_vars(Reads(x)) /\ WF_vars(Report(x)) /\ SF_vars(Answer(x))
    /\ \A s \in Servers : WF_vars(Start(s)) /\ WF_vars(Stop(s))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold ---- *)

\* A process runs only on a server one of the revision's apps is placed on: production's, with its workers, on
\* production's server alone, and one more only where the previews are placed apart from it.
LiveWherePlaced == \A s \in live : \E x \in Apps : place[x] = s

\* No visitor of an app is answered on A once it is placed on B, but one matched before, as the top of the file says.
ServedInOnePlace == \A x \in Apps : router[x] = "serve" => place[x] = A

\* Every move that is booked ends.
MovesEnd == \A x \in Apps : phase[x] = "booked" ~> phase[x] = "done"

\* An app that stays, or waits its turn to leave, runs again after a crash, whatever becomes of the other.
RunsAgain == \A x \in Apps : (Part(x, A) = "here" /\ A \notin live) ~> (A \in live \/ Part(x, A) # "here")

\* A visitor held for a move, or as the process starts again, is answered.
HeldAnswered == \A x \in Apps : waiting[x] ~> ~waiting[x]
=============================================================================
