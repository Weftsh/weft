----------------------------- MODULE EdgeLooks -----------------------------
(***************************************************************************)
(* One visitor's request at the router of the server that holds the edge   *)
(* address, while the agent writes that router one routing table after     *)
(* another (decisions 0071 and 0086; `handle` in bins/router/src/serve.rs, *)
(* `match_route` in matching.rs, `answer` in moving.rs).                   *)
(* MovedCertificates.tla has a request read its table in one step; the     *)
(* router looks at it more than once: first for whether it passes the host *)
(* on, then for the host's route, and again and again while it holds the   *)
(* request of an app that moves. Any table may be written between two      *)
(* looks.                                                                  *)
(*                                                                         *)
(* The app is deployed all along, so every table has its host once: on     *)
(* this server ("here"), moving through it and not to be answered yet      *)
(* ("moves"), or on another, passed on ("passed").                         *)
(*                                                                         *)
(* Mode "same": a look for the route that finds none takes the pass from   *)
(* that same table. "twice": such a request is told that there is no app.  *)
(* "again": the router looks for a pass once more, in whatever table is    *)
(* the newest by then.                                                     *)
(***************************************************************************)
CONSTANT Mode

ASSUME Mode \in {"same", "twice", "again"}

VARIABLES
    table,      \* what the newest table says of the app's host
    request     \* where the request is, or how it ended

vars == <<table, request>>

Tables == {"here", "moves", "passed"}
Waiting == {"came", "unpassed", "held", "missed"}
Ends == {"served", "sent", "later", "notfound"}

TypeOK == table \in Tables /\ request \in Waiting \cup Ends

Init == table \in Tables /\ request = "came"

\* The agent writes a table: the app is deployed or moved here, moves, or runs elsewhere now.
Write == \E next \in Tables \ {table} : table' = next /\ UNCHANGED request

\* The first look: whether the host is passed on.
LookForPass ==
    /\ request = "came"
    /\ request' = IF table = "passed" THEN "sent" ELSE "unpassed"
    /\ UNCHANGED table

\* The look for its route, the first or one of a held request's.
LookForRoute ==
    /\ request \in {"unpassed", "held"}
    /\ request' = CASE table = "here" -> "served"
                    [] table = "moves" -> "held"
                    [] Mode = "same" -> "sent"
                    [] Mode = "twice" -> "notfound"
                    [] OTHER -> "missed"
    /\ UNCHANGED table

LookAgain ==
    /\ request = "missed"
    /\ request' = IF table = "passed" THEN "sent" ELSE "notfound"
    /\ UNCHANGED table

\* A held request has waited as long as one does for a wake: it is told to try again.
WaitIsOver == request = "held" /\ request' = "later" /\ UNCHANGED table

Next == Write \/ LookForPass \/ LookForRoute \/ LookAgain \/ WaitIsOver

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(LookForPass) /\ WF_vars(LookForRoute) /\ WF_vars(LookAgain) /\ WF_vars(WaitIsOver)

\* Nobody is told that an app is not deployed which is.
NeverNotFound == request # "notfound"

\* Every request is answered.
Answered == <>(request \in Ends)
=============================================================================
