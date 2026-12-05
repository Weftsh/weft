------------------------------- MODULE Moves -------------------------------
(***************************************************************************)
(* Moving an app from server A to server B (decision 0071): booked, staged *)
(* on B, handed over by A (its router holds the app's requests, then its   *)
(* agent stops the app), switched to B by compare-and-set, started on B,   *)
(* its names pointed at B, and forwarded by A's router until resolvers     *)
(* have forgotten A. Meanwhile requests arrive wherever a resolver may     *)
(* still send them, another app may be placed, and the autoscaler may      *)
(* destroy A once it is drained.                                           *)
(*                                                                         *)
(* Each flag is a naive version the checks must catch:                     *)
(*   Overlap      B starts the app before A has stopped it                 *)
(*   Unheld       A stops the app before its router holds its requests     *)
(*   NoForward    A's router forgets the app at the switch                 *)
(*   EarlyEnd     A stops forwarding before resolvers forget A             *)
(*   EarlyDestroy A is destroyed once it runs nothing, while forwarding    *)
(*   Unbooked     a booking holds no room on B                             *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS Requests, Overlap, Unheld, NoForward, EarlyEnd, EarlyDestroy, Unbooked

A == "A"
B == "B"
Servers == {A, B}
Apps == {"app", "other"}
None == "none"
Cap == 1   \* each server has room for one app

VARIABLES
    place,      \* place[x]: the server app x is placed on, or None
    booked,     \* the server the move is booked onto, or None
    phase,      \* where the move is
    live,       \* the servers a process of "app" runs on
    holding,    \* A's router holds "app"'s requests
    forwarding, \* A's router forwards "app"'s requests to B
    names,      \* where the app's names point
    seen,       \* where a resolver may still send a request: names now, or within the TTL
    standing,   \* standing[s]: "active", "draining" or "gone"
    req,        \* req[r]: "new", "held", "served", "retry" (a retryable 503) or "failed"
    stopped     \* A's agent has stopped the app (Unheld may do it before the hold)

vars == <<place, booked, phase, live, holding, forwarding, names, seen, standing, req, stopped>>

Phases == {"idle", "booked", "staged", "handing", "switched", "started", "done"}

TypeOK ==
    /\ place \in [Apps -> Servers \cup {None}]
    /\ booked \in Servers \cup {None}
    /\ phase \in Phases
    /\ live \subseteq Servers
    /\ holding \in BOOLEAN /\ forwarding \in BOOLEAN /\ stopped \in BOOLEAN
    /\ names \in Servers /\ seen \subseteq Servers
    /\ standing \in [Servers -> {"active", "draining", "gone"}]
    /\ req \in [Requests -> {"new", "held", "served", "retry", "failed"}]

Init ==
    /\ place = [x \in Apps |-> IF x = "app" THEN A ELSE None]
    /\ booked = None
    /\ phase = "idle"
    /\ live = {A}
    /\ holding = FALSE /\ forwarding = FALSE /\ stopped = FALSE
    /\ names = A /\ seen = {A}
    /\ standing = [s \in Servers |-> "active"]
    /\ req = [r \in Requests |-> "new"]

\* Apps placed on s, plus a move booked onto it (unless bookings hold no room).
Taken(s) == Cardinality({x \in Apps : place[x] = s}) + (IF booked = s /\ ~Unbooked THEN 1 ELSE 0)
RoomOn(s) == standing[s] = "active" /\ Taken(s) < Cap

(* ---- the move ---- *)

\* The drain books "app" onto B: a compare-and-set on its placement, B active with room. A takes no new apps.
Book ==
    /\ phase = "idle" /\ place["app"] = A /\ RoomOn(B)
    /\ booked' = B /\ phase' = "booked"
    /\ standing' = [standing EXCEPT ![A] = "draining"]
    /\ UNCHANGED <<place, live, holding, forwarding, names, seen, req, stopped>>

\* B's agent has the build (from the bucket, or built again); or could not, which cancels the move.
Stage ==
    /\ phase = "booked"
    /\ phase' = "staged"
    /\ UNCHANGED <<place, booked, live, holding, forwarding, names, seen, standing, req, stopped>>

StageFails ==
    /\ phase = "booked"
    /\ phase' = "idle" /\ booked' = None
    /\ UNCHANGED <<place, live, holding, forwarding, names, seen, standing, req, stopped>>

\* A's router starts holding the app's requests.
Hold ==
    /\ phase = "staged" /\ ~holding
    /\ holding' = TRUE /\ phase' = "handing"
    /\ UNCHANGED <<place, booked, live, forwarding, names, seen, standing, req, stopped>>

\* A's agent stops the app: once its router holds, or (Unheld) as soon as the move is staged.
Stop ==
    /\ ~stopped
    /\ IF Unheld THEN phase \in {"staged", "handing"} ELSE phase = "handing"
    /\ stopped' = TRUE /\ live' = live \ {A}
    /\ UNCHANGED <<place, booked, phase, holding, forwarding, names, seen, standing, req>>

\* With A stopped, the placement moves to B: a compare-and-set on "still on A, booked onto B". A's router now
\* forwards to B (or, NoForward, forgets the app).
Switch ==
    /\ phase = "handing" /\ stopped /\ place["app"] = A /\ booked = B
    /\ place' = [place EXCEPT !["app"] = B] /\ booked' = None /\ phase' = "switched"
    /\ forwarding' = ~NoForward
    /\ holding' = (holding /\ ~NoForward)
    /\ UNCHANGED <<live, names, seen, standing, req, stopped>>

\* B starts the app: once it is placed there, or (Overlap) as soon as it is staged.
Start ==
    /\ B \notin live
    /\ IF Overlap THEN phase \in {"staged", "handing", "switched"} ELSE phase = "switched"
    /\ live' = live \cup {B}
    /\ phase' = IF phase = "switched" THEN "started" ELSE phase
    /\ UNCHANGED <<place, booked, holding, forwarding, names, seen, standing, req, stopped>>

\* Overlap's B started early: the move goes on to "started" once switched.
Started ==
    /\ phase = "switched" /\ B \in live
    /\ phase' = "started"
    /\ UNCHANGED <<place, booked, live, holding, forwarding, names, seen, standing, req, stopped>>

\* The names now point at B; resolvers may keep A for the TTL.
PointNames ==
    /\ phase = "started" /\ names = A
    /\ names' = B /\ seen' = {A, B}
    /\ UNCHANGED <<place, booked, phase, live, holding, forwarding, standing, req, stopped>>

\* The TTL has passed: no resolver sends a request to A any more.
Forgotten ==
    /\ names = B /\ A \in seen
    /\ seen' = {B}
    /\ UNCHANGED <<place, booked, phase, live, holding, forwarding, names, standing, req, stopped>>

\* A's router stops forwarding, with nothing held: ten minutes after the names point at B, or (EarlyEnd) as soon
\* as B runs it.
EndWindow ==
    /\ phase = "started"
    /\ \A r \in Requests : req[r] # "held"
    /\ IF EarlyEnd THEN TRUE ELSE names = B /\ seen = {B}
    /\ forwarding' = FALSE /\ holding' = FALSE /\ phase' = "done"
    /\ UNCHANGED <<place, booked, live, names, seen, standing, req, stopped>>

(* ---- around it ---- *)

\* Another app is placed where there is room.
PlaceOther ==
    /\ place["other"] = None
    /\ \E s \in Servers : RoomOn(s) /\ place' = [place EXCEPT !["other"] = s]
    /\ UNCHANGED <<booked, phase, live, holding, forwarding, names, seen, standing, req, stopped>>

\* The autoscaler destroys A once it is drained, empty and booked onto by nothing, and has stopped forwarding
\* (or, EarlyDestroy, while it still does).
Destroy ==
    /\ standing[A] = "draining"
    /\ \A x \in Apps : place[x] # A
    /\ booked # A
    /\ (~forwarding /\ ~holding) \/ EarlyDestroy
    /\ standing' = [standing EXCEPT ![A] = "gone"]
    /\ UNCHANGED <<place, booked, phase, live, holding, forwarding, names, seen, req, stopped>>

(* ---- requests ---- *)

\* A request reaches server s, one a resolver may send it to.
Arrive(r, s) ==
    /\ req[r] = "new" /\ s \in seen
    /\ req' = [req EXCEPT ![r] =
            IF standing[s] = "gone" THEN "failed"
            ELSE IF s \in live THEN "served"
            ELSE IF s = A /\ forwarding /\ B \in live THEN "served"
            ELSE IF s = A /\ (holding \/ forwarding) THEN "held"
            ELSE "failed"]
    /\ UNCHANGED <<place, booked, phase, live, holding, forwarding, names, seen, standing, stopped>>

\* A held request goes on to B once B runs the app.
Release(r) ==
    /\ req[r] = "held" /\ forwarding /\ B \in live /\ standing[A] # "gone"
    /\ req' = [req EXCEPT ![r] = "served"]
    /\ UNCHANGED <<place, booked, phase, live, holding, forwarding, names, seen, standing, stopped>>

\* A held request waited as long as a wake may: a retryable 503.
GiveUp(r) ==
    /\ req[r] = "held"
    /\ req' = [req EXCEPT ![r] = "retry"]
    /\ UNCHANGED <<place, booked, phase, live, holding, forwarding, names, seen, standing, stopped>>

Next ==
    \/ Book \/ Stage \/ StageFails \/ Hold \/ Stop \/ Switch \/ Start \/ Started
    \/ PointNames \/ Forgotten \/ EndWindow \/ PlaceOther \/ Destroy
    \/ \E r \in Requests : (\E s \in Servers : Arrive(r, s)) \/ Release(r) \/ GiveUp(r)

\* Each step of the move, once it can be taken, is (the stage may fail); a held request is answered.
Fairness ==
    /\ WF_vars(Book) /\ WF_vars(Stage) /\ WF_vars(Hold) /\ WF_vars(Stop) /\ WF_vars(Switch)
    /\ WF_vars(Start) /\ WF_vars(Started) /\ WF_vars(PointNames) /\ WF_vars(Forgotten) /\ WF_vars(EndWindow)
    /\ \A r \in Requests : WF_vars(Release(r))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold ---- *)

\* The app never runs on two servers.
OneLiveInstance == Cardinality(live) <= 1

\* No request is refused or lost: each is served, held, or told to retry.
NoneFailed == \A r \in Requests : req[r] # "failed"

\* No server holds more apps than it has room for.
RoomKept == \A s \in Servers : Cardinality({x \in Apps : place[x] = s}) <= Cap

\* B runs the app only once it is placed there, and nothing is placed on a server that is gone.
LiveWherePlaced == B \in live => place["app"] = B
NothingOnGone == \A x \in Apps : place[x] = None \/ standing[place[x]] # "gone"

\* A move that is booked ends: done, or cancelled with the app where it was.
MoveEnds == phase = "booked" ~> phase \in {"idle", "done"}

\* A held request is answered: served by B, or told to retry.
HeldAnswered == \A r \in Requests : req[r] = "held" ~> req[r] \in {"served", "retry"}
=============================================================================
