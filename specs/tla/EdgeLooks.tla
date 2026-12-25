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
(* ("moves"), or on one of two others, passed on ("second", "third").      *)
(*                                                                         *)
(* What is passed on is signed for the server it goes to (`said` in        *)
(* edge.rs), or goes over the channel to it (`connect` in hopped.rs), with *)
(* the key of that server's router. A table lists the keys of the servers  *)
(* it passes to and of no others. A server closes what comes unsigned.     *)
(*                                                                         *)
(* Mode "same": a look for the route that finds none takes the pass from   *)
(* that same table, and a server's key is taken with the pass that names   *)
(* it. "twice": a request with no route is told that there is no app.      *)
(* "again": the router looks for a pass once more, in whatever table is    *)
(* the newest by then. "keyless": the key is looked for once the server is *)
(* chosen, in whatever table is the newest by then.                        *)
(***************************************************************************)
CONSTANT Mode

ASSUME Mode \in {"same", "twice", "again", "keyless"}

VARIABLES
    table,      \* what the newest table says of the app's host
    request,    \* where the request is, or how it ended
    to          \* the server it is passed on to, or "none"

vars == <<table, request, to>>

Others == {"second", "third"}
Tables == {"here", "moves"} \cup Others
Waiting == {"came", "unpassed", "held", "missed", "chosen"}
Ends == {"served", "sent", "closed", "later", "notfound"}

TypeOK == table \in Tables /\ request \in Waiting \cup Ends /\ to \in Others \cup {"none"}

Init == table \in Tables /\ request = "came" /\ to = "none"

\* The agent writes a table: the app is deployed or moved here, moves, or runs elsewhere now.
Write == \E next \in Tables \ {table} : table' = next /\ UNCHANGED <<request, to>>

\* What becomes of the request by a look: passed on to the server this table names, or else `otherwise`.
PassedOr(otherwise) ==
    /\ request' = IF table \in Others THEN "chosen" ELSE otherwise
    /\ to' = IF table \in Others THEN table ELSE "none"
    /\ UNCHANGED table

\* The first look: whether the host is passed on.
LookForPass == request = "came" /\ PassedOr("unpassed")

\* The look for its route, the first or one of a held request's.
LookForRoute ==
    /\ request \in {"unpassed", "held"}
    /\ CASE table = "here" -> PassedOr("served")
         [] table = "moves" -> PassedOr("held")
         [] Mode \in {"same", "keyless"} -> PassedOr("missed")
         [] Mode = "twice" -> request' = "notfound" /\ UNCHANGED <<table, to>>
         [] OTHER -> request' = "missed" /\ UNCHANGED <<table, to>>

LookAgain == request = "missed" /\ PassedOr("notfound")

\* It goes to the server chosen, which takes it when its key was found.
Send ==
    /\ request = "chosen"
    /\ request' = IF Mode = "keyless" /\ table # to THEN "closed" ELSE "sent"
    /\ UNCHANGED <<table, to>>

\* A held request has waited as long as one does for a wake: it is told to try again.
WaitIsOver == request = "held" /\ request' = "later" /\ UNCHANGED <<table, to>>

Next == Write \/ LookForPass \/ LookForRoute \/ LookAgain \/ Send \/ WaitIsOver

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(LookForPass) /\ WF_vars(LookForRoute) /\ WF_vars(LookAgain) /\ WF_vars(Send) /\ WF_vars(WaitIsOver)

\* Nobody is told that an app is not deployed which is.
NeverNotFound == request # "notfound"

\* No visitor's connection is closed because this router lacks the key of the server it chose.
NeverClosed == request # "closed"

\* Every request is answered.
Answered == <>(request \in Ends)
=============================================================================
