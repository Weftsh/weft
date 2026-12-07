--------------------------- MODULE RouterHandover ---------------------------
(***************************************************************************)
(* A server's router moving to a new release (decision 0115;               *)
(* bins/router/src/handover.rs).                                           *)
(*                                                                         *)
(* The old router sees the release change and starts the new one, which   *)
(* takes the listening sockets from it, starts taking connections and says *)
(* so. Only then does the old one stop taking them, answer what it took,   *)
(* write its last load report and go; and only then does the new one read *)
(* that report, to carry the counts on, and start writing its own. A new   *)
(* router may die before it says it is serving: the old one then carries   *)
(* on. Visitors connect at any time: a connection made while some router   *)
(* holds the sockets waits in the kernel's queue until a router takes it,  *)
(* and one made while none does is refused, as are those waiting when the *)
(* last router holding them goes.                                          *)
(*                                                                         *)
(* Mode "handover": as above. "restart": the old router stops, drains and  *)
(* goes, and the new one binds the ports afresh, as systemd's restart did. *)
(* "trusting": the old router stops as soon as it has handed the sockets   *)
(* over, without waiting for the new one to say it serves. "eager": the    *)
(* new router reads the last report and writes its own as soon as it      *)
(* serves, while the old one may still be answering.                       *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Conns,      \* the visitors' connections
    Mode

VARIABLES
    old,        \* "serving", "offering" (the new one started), "draining", "gone"
    new,        \* "none", "started", "took" (holds the sockets), "serving", "reporting", "died"
    tried,      \* the old router has started a new one for this release
    conn,       \* conn[c]: "none", "queued", "atOld", "atNew", "answered", "refused"
    oldCount,   \* requests the old router answered
    newCount,   \* requests the new router answered
    file,       \* the count in the last load report written
    before      \* what the new router read of it, to carry on from

vars == <<old, new, tried, conn, oldCount, newCount, file, before>>

OldAccepts == old \in {"serving", "offering"}
NewAccepts == new \in {"serving", "reporting"}
NewHolds == new \in {"took", "serving", "reporting"}
\* The listening sockets stay open while any router holds them.
Open(o, n) == o /= "gone" \/ n \in {"took", "serving", "reporting"}

\* What closing the last hold on the sockets does to the connections waiting in their queue.
Closing(o, n) ==
    IF Open(o, n) THEN conn
    ELSE [c \in Conns |-> IF conn[c] = "queued" THEN "refused" ELSE conn[c]]

Init ==
    /\ old = "serving"
    /\ new = "none"
    /\ tried = FALSE
    /\ conn = [c \in Conns |-> "none"]
    /\ oldCount = 0
    /\ newCount = 0
    /\ file = 0
    /\ before = 0

Arrive(c) ==
    /\ conn[c] = "none"
    /\ conn' = [conn EXCEPT ![c] = IF Open(old, new) THEN "queued" ELSE "refused"]
    /\ UNCHANGED <<old, new, tried, oldCount, newCount, file, before>>

TakeOld(c) ==
    /\ OldAccepts /\ conn[c] = "queued"
    /\ conn' = [conn EXCEPT ![c] = "atOld"]
    /\ UNCHANGED <<old, new, tried, oldCount, newCount, file, before>>

TakeNew(c) ==
    /\ NewAccepts /\ conn[c] = "queued"
    /\ conn' = [conn EXCEPT ![c] = "atNew"]
    /\ UNCHANGED <<old, new, tried, oldCount, newCount, file, before>>

AnswerOld(c) ==
    /\ conn[c] = "atOld"
    /\ conn' = [conn EXCEPT ![c] = "answered"]
    /\ oldCount' = oldCount + 1
    /\ UNCHANGED <<old, new, tried, newCount, file, before>>

AnswerNew(c) ==
    /\ conn[c] = "atNew"
    /\ conn' = [conn EXCEPT ![c] = "answered"]
    /\ newCount' = newCount + 1
    /\ UNCHANGED <<old, new, tried, oldCount, file, before>>

\* The old router's report, every second until it goes; the new one's once it reports.
ReportOld ==
    /\ old /= "gone" /\ file /= oldCount
    /\ file' = oldCount
    /\ UNCHANGED <<old, new, tried, conn, oldCount, newCount, before>>

ReportNew ==
    /\ new = "reporting" /\ file /= before + newCount
    /\ file' = before + newCount
    /\ UNCHANGED <<old, new, tried, conn, oldCount, newCount, before>>

\* The release changes: the old router starts the new one (or, restarting, stops).
Release ==
    /\ old = "serving" /\ ~tried
    /\ tried' = TRUE
    /\ IF Mode = "restart"
          THEN old' = "draining" /\ UNCHANGED new
          ELSE old' = "offering" /\ new' = "started"
    /\ UNCHANGED <<conn, oldCount, newCount, file, before>>

\* The new router takes the sockets: from the old one, or, restarting, by binding the ports once the old one is gone.
Take ==
    /\ IF Mode = "restart" THEN old = "gone" /\ new = "none" ELSE new = "started"
    /\ new' = "took"
    /\ IF Mode = "trusting" THEN old' = "draining" ELSE UNCHANGED old
    /\ UNCHANGED <<tried, conn, oldCount, newCount, file, before>>

Serve ==
    /\ new = "took"
    /\ new' = IF Mode = "eager" THEN "reporting" ELSE "serving"
    /\ before' = IF Mode = "eager" THEN file ELSE before
    /\ UNCHANGED <<old, tried, conn, oldCount, newCount, file>>

\* The old router hears that the new one serves, and stops taking connections.
Handed ==
    /\ Mode \in {"handover", "eager"}
    /\ old = "offering" /\ new \in {"serving", "reporting"}
    /\ old' = "draining"
    /\ UNCHANGED <<new, tried, conn, oldCount, newCount, file, before>>

\* Drained: its last report written, it goes, and with it its hold on the sockets.
Go ==
    /\ old = "draining"
    /\ \A c \in Conns : conn[c] /= "atOld"
    /\ file = oldCount
    /\ old' = "gone"
    /\ conn' = Closing("gone", new)
    /\ UNCHANGED <<new, tried, oldCount, newCount, file, before>>

\* The new router hears the old one has gone, reads its last report and starts its own.
CarryOn ==
    /\ new = "serving" /\ old = "gone"
    /\ new' = "reporting"
    /\ before' = file
    /\ UNCHANGED <<old, tried, conn, oldCount, newCount, file>>

\* A new router that dies before it says it serves, and the old one carrying on if it still can.
Die ==
    /\ new \in {"started", "took"}
    /\ new' = "died"
    /\ conn' = Closing(old, "died")
    /\ UNCHANGED <<old, tried, oldCount, newCount, file, before>>

CarryOnOld ==
    /\ old = "offering" /\ new = "died"
    /\ old' = "serving"
    /\ UNCHANGED <<new, tried, conn, oldCount, newCount, file, before>>

Fair ==
    \/ \E c \in Conns : TakeOld(c) \/ TakeNew(c) \/ AnswerOld(c) \/ AnswerNew(c)
    \/ ReportOld \/ ReportNew \/ Take \/ Serve \/ Handed \/ Go \/ CarryOn \/ CarryOnOld

Next == Fair \/ Release \/ Die \/ \E c \in Conns : Arrive(c)

Spec == Init /\ [][Next]_vars /\ WF_vars(Fair)

-----------------------------------------------------------------------------
TypeOK ==
    /\ old \in {"serving", "offering", "draining", "gone"}
    /\ new \in {"none", "started", "took", "serving", "reporting", "died"}
    /\ conn \in [Conns -> {"none", "queued", "atOld", "atNew", "answered", "refused"}]

\* No visitor is refused: some router holds the sockets whenever one connects, and while one waits.
NeverRefused == \A c \in Conns : conn[c] /= "refused"

\* Never two routers writing the load report at once.
OneReporter == ~(old /= "gone" /\ new = "reporting")

\* Once the old router has gone, the new one's report counts every request either answered, each once.
CountedOnce == (old = "gone" /\ new = "reporting") => before = oldCount

\* Every visitor who connects is answered.
Answered == \A c \in Conns : conn[c] = "queued" ~> conn[c] = "answered"

\* In the end one router takes connections: the new one, or the old one if the new one died.
OneInTheEnd == <>[](OldAccepts # NewAccepts)
=============================================================================
