------------------------------- MODULE Moves -------------------------------
(***************************************************************************)
(* Moving an app from server A to server B (decision 0071). The control    *)
(* plane books the move onto B, B's agent stages the build, A's agent sees *)
(* it staged, its router holds the app's requests and the agent stops the  *)
(* app and reports it stopped, naming the move; the control plane switches *)
(* the placement to B by compare-and-set, B starts the app (its router     *)
(* holding requests as during a wake), the app's names follow the          *)
(* placement, and A's router forwards to B until resolvers have forgotten  *)
(* A. A move that is booked or staged may be cancelled (the stage failed,  *)
(* the target was lost), and A runs the app again; the drain may then book *)
(* another. Meanwhile requests arrive wherever a resolver may send them,   *)
(* another app may be placed, and the autoscaler may destroy A.            *)
(*                                                                         *)
(* Each flag is a naive version the checks must catch:                     *)
(*   Overlap      B starts the app as soon as it is staged                 *)
(*   Unheld       A stops the app before its router holds its requests     *)
(*   NoForward    A's router forgets the app at the switch                 *)
(*   EarlyEnd     A stops forwarding before resolvers forget A             *)
(*   EarlyDestroy A is destroyed once it runs nothing, while forwarding    *)
(*   Unbooked     a booking holds no room on B                             *)
(*   Unfenced     the switch is not a compare-and-set on the move          *)
(*   Anonymous    A's report that it stopped names no move                 *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS Requests, MaxMoves,
          Overlap, Unheld, NoForward, EarlyEnd, EarlyDestroy, Unbooked, Unfenced, Anonymous

A == "A"
B == "B"
Servers == {A, B}
Apps == {"app", "other"}
None == "none"
Cap == 1   \* each server has room for one app

\* The phases of one move as the control plane records it, and every step between them: equal to
\* `crates/domain/src/moves.rs`'s table (a conformance test).
Phases == {"none", "booked", "staged", "switched", "started", "done", "cancelled"}

\* BEGIN TRANSITIONS
Transitions == {
    <<"none", "book", "booked">>,
    <<"booked", "stage", "staged">>,
    <<"booked", "cancel", "cancelled">>,
    <<"staged", "cancel", "cancelled">>,
    <<"staged", "switch", "switched">>,
    <<"switched", "start", "started">>,
    <<"started", "end", "done">>
}
\* END TRANSITIONS

VARIABLES
    place,      \* place[x]: the server app x is placed on, or None
    booked,     \* the server the move is booked onto, or None
    phase,      \* the move's phase
    move,       \* the move's number: each booking is a new move
    reported,   \* the move A's agent last reported it stopped the app for, on its way (0: none)
    live,       \* the servers a process of "app" runs on
    holding,    \* A's router holds "app"'s requests
    stopped,    \* A's agent has stopped the app for a move
    forwarding, \* A's router forwards "app"'s requests to B
    names,      \* where the app's names point
    seen,       \* where a resolver may send a request: where the names point, or pointed within the TTL
    standing,   \* standing[s]: "active", "draining" or "gone"
    req         \* req[r]: "new", "heldA", "heldB", "served", "retry" (a retryable 503) or "failed"

vars == <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing, req>>

TypeOK ==
    /\ place \in [Apps -> Servers \cup {None}]
    /\ booked \in Servers \cup {None}
    /\ phase \in Phases
    /\ move \in 0..MaxMoves /\ reported \in 0..MaxMoves
    /\ live \subseteq Servers
    /\ holding \in BOOLEAN /\ stopped \in BOOLEAN /\ forwarding \in BOOLEAN
    /\ names \in Servers /\ seen \subseteq Servers
    /\ standing \in [Servers -> {"active", "draining", "gone"}]
    /\ req \in [Requests -> {"new", "heldA", "heldB", "served", "retry", "failed"}]

Init ==
    /\ place = [x \in Apps |-> IF x = "app" THEN A ELSE None]
    /\ booked = None /\ phase = "none" /\ move = 0 /\ reported = 0
    /\ live = {A}
    /\ holding = FALSE /\ stopped = FALSE /\ forwarding = FALSE
    /\ names = A /\ seen = {A}
    /\ standing = [s \in Servers |-> "active"]
    /\ req = [r \in Requests |-> "new"]

\* Apps placed on s, plus a move booked onto it (unless bookings hold no room).
Taken(s) == Cardinality({x \in Apps : place[x] = s}) + (IF booked = s /\ ~Unbooked THEN 1 ELSE 0)
RoomOn(s) == standing[s] = "active" /\ Taken(s) < Cap

(* ---- the control plane ---- *)

\* The drain books "app" onto B: a compare-and-set on its placement, no move in flight, B active with room.
\* A takes no new apps.
Book ==
    /\ phase \in {"none", "cancelled"} /\ move < MaxMoves
    /\ place["app"] = A /\ RoomOn(B)
    /\ booked' = B /\ phase' = "booked" /\ move' = move + 1
    /\ standing' = [standing EXCEPT ![A] = "draining"]
    /\ UNCHANGED <<place, reported, live, holding, stopped, forwarding, names, seen, req>>

\* B's agent reports the build staged (from the bucket, or built again).
Stage ==
    /\ phase = "booked"
    /\ phase' = "staged"
    /\ UNCHANGED <<place, booked, move, reported, live, holding, stopped, forwarding, names, seen, standing, req>>

\* The stage failed, or the target was lost: the move is cancelled, the app still placed on A.
Cancel ==
    /\ phase \in {"booked", "staged"}
    /\ phase' = "cancelled" /\ booked' = None
    /\ UNCHANGED <<place, move, reported, live, holding, stopped, forwarding, names, seen, standing, req>>

\* A's report reaches the control plane, which moves the placement to B: a compare-and-set on "this move, still
\* staged, the app still on A" (Unfenced: the app still on A; Anonymous: whichever move the report was for).
Switch ==
    /\ reported # 0
    /\ Anonymous \/ reported = move
    /\ Unfenced \/ (phase = "staged" /\ booked = B)
    /\ place["app"] = A
    /\ place' = [place EXCEPT !["app"] = B] /\ booked' = None /\ phase' = "switched" /\ reported' = 0
    /\ forwarding' = ~NoForward
    /\ holding' = (holding /\ ~NoForward)
    /\ UNCHANGED <<move, live, stopped, names, seen, standing, req>>

\* B's agent reports the app running there.
Running ==
    /\ phase = "switched" /\ B \in live
    /\ phase' = "started"
    /\ UNCHANGED <<place, booked, move, reported, live, holding, stopped, forwarding, names, seen, standing, req>>

\* The names follow the placement: published pointing at B. Resolvers may keep A for the TTL.
PointNames ==
    /\ place["app"] = B /\ names = A
    /\ names' = B /\ seen' = {A, B}
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, standing, req>>

\* The TTL has passed: no resolver sends a request to A any more.
Forgotten ==
    /\ names = B /\ A \in seen
    /\ seen' = {B}
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, standing, req>>

\* The window ends, with nothing held at A: ten minutes after the names point at B (EarlyEnd: once B runs it).
EndWindow ==
    /\ phase = "started"
    /\ \A r \in Requests : req[r] # "heldA"
    /\ EarlyEnd \/ (names = B /\ seen = {B})
    /\ forwarding' = FALSE /\ holding' = FALSE /\ phase' = "done"
    /\ UNCHANGED <<place, booked, move, reported, live, stopped, names, seen, standing, req>>

(* ---- the leaving server ---- *)

\* A's router holds the app's requests once the move is staged.
Hold ==
    /\ phase = "staged" /\ place["app"] = A /\ ~holding
    /\ holding' = TRUE
    /\ UNCHANGED <<place, booked, phase, move, reported, live, stopped, forwarding, names, seen, standing, req>>

\* A's agent stops the app once its router holds (Unheld: as soon as the move is staged).
Stop ==
    /\ phase = "staged" /\ place["app"] = A /\ ~stopped /\ (holding \/ Unheld)
    /\ stopped' = TRUE /\ live' = live \ {A}
    /\ UNCHANGED <<place, booked, phase, move, reported, holding, forwarding, names, seen, standing, req>>

\* A's agent reports it stopped the app, for the move it sees staged.
Report ==
    /\ phase = "staged" /\ stopped /\ reported # move
    /\ reported' = move
    /\ UNCHANGED <<place, booked, phase, move, live, holding, stopped, forwarding, names, seen, standing, req>>

\* With no staged move asking for it, A runs the app placed on it again and its router stops holding.
Restart ==
    /\ place["app"] = A /\ phase \in {"booked", "cancelled"} /\ (holding \/ stopped)
    /\ live' = live \cup {A} /\ holding' = FALSE /\ stopped' = FALSE
    /\ UNCHANGED <<place, booked, phase, move, reported, forwarding, names, seen, standing, req>>

(* ---- the target ---- *)

\* B starts the app once it is placed there (Overlap: as soon as it is staged).
Start ==
    /\ B \notin live
    /\ place["app"] = B \/ (Overlap /\ phase = "staged")
    /\ live' = live \cup {B}
    /\ UNCHANGED <<place, booked, phase, move, reported, holding, stopped, forwarding, names, seen, standing, req>>

(* ---- around it ---- *)

\* Another app is placed where there is room.
PlaceOther ==
    /\ place["other"] = None
    /\ \E s \in Servers : RoomOn(s) /\ place' = [place EXCEPT !["other"] = s]
    /\ UNCHANGED <<booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing, req>>

\* The autoscaler destroys A once it is drained, runs nothing, is booked onto by nothing and has stopped forwarding
\* (EarlyDestroy: while it still does).
Destroy ==
    /\ standing[A] = "draining"
    /\ \A x \in Apps : place[x] # A
    /\ booked # A
    /\ (~forwarding /\ ~holding) \/ EarlyDestroy
    /\ standing' = [standing EXCEPT ![A] = "gone"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, req>>

\* A person stops the drain (`weft servers undrain`): A takes apps again, at any point of the move. The move under way
\* goes on to its end, and nothing more is booked off A.
Undrain ==
    /\ standing[A] = "draining"
    /\ standing' = [standing EXCEPT ![A] = "active"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, req>>

(* ---- requests ---- *)

\* A request reaches server s, one a resolver may send it to. B's router holds a request for an app placed on it
\* that is not running yet, as during a wake.
Arrive(r, s) ==
    /\ req[r] = "new" /\ s \in seen
    /\ req' = [req EXCEPT ![r] =
            IF standing[s] = "gone" THEN "failed"
            ELSE IF s \in live THEN "served"
            ELSE IF s = A /\ forwarding /\ B \in live THEN "served"
            ELSE IF s = A /\ (holding \/ forwarding) THEN "heldA"
            ELSE IF s = B /\ place["app"] = B THEN "heldB"
            ELSE "failed"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing>>

\* A held request is served: by A running the app again, by B through A's forwarding, or by B itself.
Release(r) ==
    /\ \/ req[r] = "heldA" /\ (A \in live \/ (forwarding /\ B \in live)) /\ standing[A] # "gone"
       \/ req[r] = "heldB" /\ B \in live
    /\ req' = [req EXCEPT ![r] = "served"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing>>

\* A held request waited as long as a wake may: a retryable 503.
GiveUp(r) ==
    /\ req[r] \in {"heldA", "heldB"}
    /\ req' = [req EXCEPT ![r] = "retry"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing>>

Next ==
    \/ Book \/ Stage \/ Cancel \/ Switch \/ Running \/ PointNames \/ Forgotten \/ EndWindow
    \/ Hold \/ Stop \/ Report \/ Restart \/ Start \/ PlaceOther \/ Destroy \/ Undrain
    \/ \E r \in Requests : (\E s \in Servers : Arrive(r, s)) \/ Release(r) \/ GiveUp(r)

\* Every step but a cancellation, a placement and a request's arrival or giving up is taken once it can be.
Fairness ==
    /\ WF_vars(Book) /\ WF_vars(Stage) /\ WF_vars(Switch) /\ WF_vars(Running) /\ WF_vars(PointNames)
    /\ WF_vars(Forgotten) /\ WF_vars(EndWindow) /\ WF_vars(Hold) /\ WF_vars(Stop) /\ WF_vars(Report)
    /\ WF_vars(Restart) /\ WF_vars(Start)
    /\ \A r \in Requests : WF_vars(Release(r))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold ---- *)

\* The app never runs on two servers.
OneLiveInstance == Cardinality(live) <= 1

\* No request is refused or lost: each is served, held, or told to retry.
NoneFailed == \A r \in Requests : req[r] # "failed"

\* No server holds more apps than it has room for.
RoomKept == \A s \in Servers : Cardinality({x \in Apps : place[x] = s}) <= Cap

\* B runs the app only where it is placed, and nothing is placed on a server that is gone.
LiveWherePlaced == B \in live => place["app"] = B
NothingOnGone == \A x \in Apps : place[x] = None \/ standing[place[x]] # "gone"

\* The move's phase changes only by the table, and a new move starts booked.
StepsInTable ==
    [][/\ move' # move => phase' = "booked"
       /\ (move' = move /\ phase' # phase) => \E t \in Transitions : t[1] = phase /\ t[3] = phase']_vars

\* A move that is booked ends: done, or cancelled.
MoveEnds == phase = "booked" ~> phase \in {"done", "cancelled"}

\* A held request is answered: served, or told to retry.
HeldAnswered == \A r \in Requests : req[r] \in {"heldA", "heldB"} ~> req[r] \in {"served", "retry"}

\* After a move is cancelled, the app runs on A again, or another move has begun.
RunsAgain == phase = "cancelled" ~> (A \in live \/ phase # "cancelled")
=============================================================================
