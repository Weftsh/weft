------------------------------ MODULE AppPorts ------------------------------
(***************************************************************************)
(* App ports: when the agent tells the router where a web app listens      *)
(* (bins/agent/src/starting.rs, listener.rs, restarts.rs).                 *)
(*                                                                         *)
(* The agent picks a port that is free, starts the app with it, and asks   *)
(* the port until something answers. Then, a step later, it reads whose    *)
(* socket listens there. Between the two everything goes on: the app       *)
(* begins to listen or ends, and another program lets go of the port. One  *)
(* that holds it for a moment only is ordinary: the agent's own check that *)
(* the port was free, kept open by a program another thread was starting.  *)
(*                                                                         *)
(* Mode "looks": a port nothing listens on by the time the agent reads is  *)
(* asked again. "trusting": it counts as the app's, as it did until #303.  *)
(* "refused": an agent that is not root is refused what an app that ended  *)
(* had open, cannot tell whose socket it is, and takes another program's   *)
(* for the app's, as it did until #582.                                    *)
(*                                                                         *)
(* An app's program that finds the port taken ends, or, where Weft's own   *)
(* server host runs it (server-host.mjs), runs on: what answers there may  *)
(* be a server the app started in a way the host does not see. It looks    *)
(* again. "leaves": it looked once, as it did until #733.                  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Others,     \* how often another program takes the port
    Ends        \* how often the app ends by itself once it listens

VARIABLES
    app,        \* "starting", "waiting" (it runs, and found the port taken), "listening", "ended"
    other,      \* another program listens on the port
    agent,      \* "asking", "answered" (something took its connection), "serving", "down"
    table,      \* the router is told the app is on the port
    unseen,     \* the port was put in the table while the app did not listen on it
    others, ends

vars == <<app, other, agent, table, unseen, others, ends>>

TypeOK ==
    /\ app \in {"starting", "waiting", "listening", "ended"}
    /\ other \in BOOLEAN
    /\ agent \in {"asking", "answered", "serving", "down"}
    /\ table \in BOOLEAN
    /\ unseen \in BOOLEAN
    /\ others \in 0..Others
    /\ ends \in 0..Ends

Init ==
    /\ app = "starting"
    /\ other = FALSE
    /\ agent = "asking"
    /\ table = FALSE
    /\ unseen = FALSE
    /\ others = 0
    /\ ends = 0

\* Another program listens on the port before the app does.
OtherTakes ==
    /\ app /= "listening" /\ ~other /\ others < Others
    /\ other' = TRUE
    /\ others' = others + 1
    /\ UNCHANGED <<app, agent, table, unseen, ends>>

OtherLetsGo ==
    /\ other
    /\ other' = FALSE
    /\ UNCHANGED <<app, agent, table, unseen, others, ends>>

\* The app listens, or ends because it cannot, or leaves the port to whoever answers there.
AppListens ==
    /\ app = "starting"
    /\ app' \in IF other THEN {"ended", "waiting"} ELSE {"listening"}
    /\ UNCHANGED <<other, agent, table, unseen, others, ends>>

\* Nobody answers there any more: the port is the app's to listen on after all.
AppLooksAgain ==
    /\ app = "waiting" /\ ~other /\ Mode /= "leaves"
    /\ app' = "listening"
    /\ UNCHANGED <<other, agent, table, unseen, others, ends>>

AppEnds ==
    /\ app = "listening" /\ ends < Ends
    /\ app' = "ended"
    /\ ends' = ends + 1
    /\ UNCHANGED <<other, agent, table, unseen, others>>

\* The agent asks the port, and something takes its connection.
Asks ==
    /\ agent = "asking"
    /\ app = "listening" \/ other
    /\ agent' = "answered"
    /\ UNCHANGED <<app, other, table, unseen, others, ends>>

\* Then it reads whose socket listens there now.
Reads ==
    /\ agent = "answered"
    /\ \/ /\ \/ app = "listening"
             \/ ~other /\ Mode = "trusting"
             \/ app = "ended" /\ other /\ Mode = "refused"
          /\ agent' = "serving"
          /\ table' = TRUE
          /\ unseen' = (unseen \/ app /= "listening")
          /\ UNCHANGED <<app, other>>
       \/ /\ app /= "listening" /\ ~other /\ Mode /= "trusting"
          /\ agent' = "asking"
          /\ UNCHANGED <<app, other, table, unseen>>
       \* Another program's: the app is stopped, and started on a port that is free.
       \/ /\ app /= "listening" /\ other /\ ~(app = "ended" /\ Mode = "refused")
          /\ agent' = "asking"
          /\ app' = "starting"
          /\ other' = FALSE
          /\ UNCHANGED <<table, unseen>>
    /\ UNCHANGED <<others, ends>>

\* It sees that the app ended: while it asks, or later, when it follows what runs.
SeesTheEnd ==
    /\ agent \in {"asking", "serving"} /\ app = "ended"
    /\ agent' = "down"
    /\ table' = FALSE
    /\ UNCHANGED <<app, other, unseen, others, ends>>

\* An app that is down starts again, on a port that is free.
StartsAgain ==
    /\ agent = "down"
    /\ agent' = "asking"
    /\ app' = "starting"
    /\ other' = FALSE
    /\ UNCHANGED <<table, unseen, others, ends>>

Next ==
    \/ OtherTakes \/ OtherLetsGo \/ AppListens \/ AppLooksAgain \/ AppEnds
    \/ Asks \/ Reads \/ SeesTheEnd \/ StartsAgain

Fairness ==
    /\ WF_vars(OtherLetsGo) /\ WF_vars(AppListens) /\ WF_vars(AppLooksAgain)
    /\ WF_vars(Asks) /\ WF_vars(Reads) /\ WF_vars(SeesTheEnd) /\ WF_vars(StartsAgain)

Spec == Init /\ [][Next]_vars /\ Fairness

\* The router is only ever told of a port the app itself listened on when the agent looked.
OnlyWhereItListens == ~unseen

\* An app that ended is not left in the table: it serves again, or is shown as down.
AnEndIsSeen == (table /\ app = "ended") ~> (~table \/ app = "listening")

\* However often it ends or loses its port, the app serves in the end.
ServesInTheEnd == <>[](table /\ app = "listening")

=============================================================================
