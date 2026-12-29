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
(* another app may be placed, and the autoscaler may destroy A. That each  *)
(* step is reported is taken for granted here: UnroutedMoves has the moves *)
(* no agent reports on.                                                    *)
(*                                                                         *)
(* With Failures, A or B may die at any point (decision 0177): its agent,  *)
(* its router and its apps go at once. The failover cancels a move that    *)
(* holds room and touches a dead server, then starts each app placed on a  *)
(* dead server on one that is not, C (room for both apps) or A once it     *)
(* takes apps again, ending in the same compare-and-set a move of it that  *)
(* has switched or started: B can no longer finish it. It may also cancel  *)
(* one that has switched or started once A, the server it left, is dead,   *)
(* the app staying on B: a move whose row this release cannot read, which  *)
(* no pass takes a step of.                                                *)
(*                                                                         *)
(* An app takes one place on any server here. How much it takes may differ *)
(* from server to server (decision 0257): the store counts the figure it   *)
(* books, and writes it at the switch. With HasService, a marketplace      *)
(* service takes one too, for as long as the team has it, and stays on its *)
(* server. That A is not destroyed with it there is not claimed (#2096).   *)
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
(*   Uncancelled  the failover leaves a move that holds room as it is      *)
(*   Blocked      the failover refuses an app whose move has switched      *)
(*   Unended      the failover moves the app but leaves its move as it is  *)
(*   Hasty        the failover cancels a switched move that B's death      *)
(*                alone touches, before the app is started elsewhere       *)
(*   Uncounted    what a service holds is left out of what is taken        *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS Requests, MaxMoves, Failures,
          Overlap, Unheld, NoForward, EarlyEnd, EarlyDestroy, Unbooked, Unfenced, Anonymous,
          Uncancelled, Blocked, Unended, Hasty, HasService, Uncounted

A == "A"
B == "B"
C == "C"
Servers == {A, B, C}
Apps == {"app", "other"}
None == "none"
Cap(s) == IF s = C THEN 2 ELSE 1   \* A and B have room for one app, or the service, and C for both apps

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
    <<"switched", "fail", "cancelled">>,
    <<"started", "end", "done">>,
    <<"started", "fail", "cancelled">>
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
    dead,       \* the servers that have died
    service,    \* the server the team's marketplace service holds memory on, or None
    req         \* req[r]: "new", held at a server ("heldA"...), "served", "retry" (a retryable 503), "failed"
                \* (refused), or "lost" (held by a server that died)

\* All but the service, which only its own two steps change.
apps == <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing, dead,
          req>>
vars == <<apps, service>>

Held(s) == CASE s = A -> "heldA" [] s = B -> "heldB" [] OTHER -> "heldC"
Outcomes == {"new", "served", "retry", "failed", "lost"} \cup {Held(s) : s \in Servers}

TypeOK ==
    /\ place \in [Apps -> Servers \cup {None}]
    /\ booked \in Servers \cup {None}
    /\ phase \in Phases
    /\ move \in 0..MaxMoves /\ reported \in 0..MaxMoves
    /\ live \subseteq Servers
    /\ holding \in BOOLEAN /\ stopped \in BOOLEAN /\ forwarding \in BOOLEAN
    /\ names \in Servers /\ seen \subseteq Servers
    /\ standing \in [Servers -> {"active", "draining", "gone"}]
    /\ dead \subseteq {A, B}
    /\ req \in [Requests -> Outcomes]
    /\ service \in Servers \cup {None}

Init ==
    /\ place = [x \in Apps |-> IF x = "app" THEN A ELSE None]
    /\ booked = None /\ phase = "none" /\ move = 0 /\ reported = 0
    /\ live = {A}
    /\ holding = FALSE /\ stopped = FALSE /\ forwarding = FALSE
    /\ names = A /\ seen = {A}
    /\ standing = [s \in Servers |-> "active"]
    /\ dead = {}
    /\ req = [r \in Requests |-> "new"]
    /\ service = None

\* Apps placed on s, plus a move booked onto it (unless bookings hold no room), plus the service on it (unless
\* services are not counted).
Taken(s) == Cardinality({x \in Apps : place[x] = s}) + (IF booked = s /\ ~Unbooked THEN 1 ELSE 0)
            + (IF service = s /\ ~Uncounted THEN 1 ELSE 0)
RoomOn(s) == standing[s] = "active" /\ Taken(s) < Cap(s)

(* ---- the control plane ---- *)

\* The drain books "app" onto B: a compare-and-set on its placement, no move in flight, B active with room.
\* A takes no new apps.
Book ==
    /\ phase \in {"none", "cancelled"} /\ move < MaxMoves
    /\ place["app"] = A /\ RoomOn(B)
    /\ booked' = B /\ phase' = "booked" /\ move' = move + 1
    /\ standing' = [standing EXCEPT ![A] = "draining"]
    /\ UNCHANGED <<place, reported, live, holding, stopped, forwarding, names, seen, dead, req>>

\* B's agent reports the build staged (from the bucket, or built again).
Stage ==
    /\ phase = "booked" /\ B \notin dead
    /\ phase' = "staged"
    /\ UNCHANGED <<place, booked, move, reported, live, holding, stopped, forwarding, names, seen, standing, dead, req>>

\* The stage failed, or the target was lost: the move is cancelled, the app still placed on A.
Cancel ==
    /\ phase \in {"booked", "staged"}
    /\ phase' = "cancelled" /\ booked' = None
    /\ UNCHANGED <<place, move, reported, live, holding, stopped, forwarding, names, seen, standing, dead, req>>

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
    /\ UNCHANGED <<move, live, stopped, names, seen, standing, dead, req>>

\* B's agent reports the app running there.
Running ==
    /\ phase = "switched" /\ B \in live
    /\ phase' = "started"
    /\ UNCHANGED <<place, booked, move, reported, live, holding, stopped, forwarding, names, seen, standing, dead, req>>

\* The names follow the placement. Resolvers may keep the old answer for the TTL.
PointNames ==
    /\ place["app"] # None /\ names # place["app"]
    /\ names' = place["app"] /\ seen' = seen \cup {place["app"]}
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, standing, dead, req>>

\* The TTL has passed: no resolver sends a request anywhere else.
Forgotten ==
    /\ seen # {names}
    /\ seen' = {names}
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, standing,
                   dead, req>>

\* The window ends, with nothing held at A: ten minutes after the names point at B (EarlyEnd: once B runs it).
EndWindow ==
    /\ phase = "started"
    /\ \A r \in Requests : req[r] # Held(A)
    /\ EarlyEnd \/ (names = B /\ seen = {B})
    /\ forwarding' = FALSE /\ holding' = FALSE /\ phase' = "done"
    /\ UNCHANGED <<place, booked, move, reported, live, stopped, names, seen, standing, dead, req>>

\* The failover cancels a move that holds room and touches a dead server: neither end can finish it.
FailoverCancel ==
    /\ ~Uncancelled
    /\ phase \in {"booked", "staged"} /\ (A \in dead \/ B \in dead)
    /\ Cancel

\* The failover cancels a move that has switched or started off a dead server, for a row nobody can read: the app
\* stays on B, and what A's router held and forwarded went with it (Hasty: also where B alone is dead, and A forwards
\* still). It may, and need not: a move that reads goes on to its end.
FailoverCancelSwitched ==
    /\ phase \in {"switched", "started"} /\ (A \in dead \/ (Hasty /\ B \in dead))
    /\ phase' = "cancelled"
    /\ UNCHANGED <<place, booked, move, reported, live, holding, stopped, forwarding, names, seen, standing, dead, req>>

\* The failover starts app x, placed on a dead server, on t: by compare-and-set on its placement, t up and active
\* with room, and no move of it holding room. A move of it that switched or started is cancelled in the same step,
\* and A, its router no longer holding or forwarding, answers what it held unless it is where x goes now
\* (Blocked: a switched move refuses it; Unended: its move is left as it is).
FailOver(x, t) ==
    /\ place[x] \in dead /\ t \notin dead /\ RoomOn(t)
    /\ x = "app" => phase \notin {"booked", "staged"} /\ ~(Blocked /\ phase = "switched")
    /\ place' = [place EXCEPT ![x] = t]
    /\ IF x = "app" /\ phase \in {"switched", "started"} /\ ~Unended
          THEN /\ phase' = "cancelled" /\ forwarding' = FALSE /\ holding' = FALSE
               /\ req' = [r \in Requests |-> IF req[r] = Held(A) /\ t # A THEN "failed" ELSE req[r]]
          ELSE UNCHANGED <<phase, forwarding, holding, req>>
    /\ UNCHANGED <<booked, move, reported, live, stopped, names, seen, standing, dead>>

(* ---- the servers ---- *)

\* A's router holds the app's requests once the move is staged.
Hold ==
    /\ phase = "staged" /\ place["app"] = A /\ ~holding /\ A \notin dead
    /\ holding' = TRUE
    /\ UNCHANGED <<place, booked, phase, move, reported, live, stopped, forwarding, names, seen, standing, dead, req>>

\* A's agent stops the app once its router holds (Unheld: as soon as the move is staged).
Stop ==
    /\ phase = "staged" /\ place["app"] = A /\ ~stopped /\ (holding \/ Unheld) /\ A \notin dead
    /\ stopped' = TRUE /\ live' = live \ {A}
    /\ UNCHANGED <<place, booked, phase, move, reported, holding, forwarding, names, seen, standing, dead, req>>

\* A's agent reports it stopped the app, for the move it sees staged.
Report ==
    /\ phase = "staged" /\ stopped /\ reported # move /\ A \notin dead
    /\ reported' = move
    /\ UNCHANGED <<place, booked, phase, move, live, holding, stopped, forwarding, names, seen, standing, dead, req>>

\* With no staged move asking for it, A runs the app placed on it again and its router stops holding.
Restart ==
    /\ place["app"] = A /\ phase # "staged" /\ (holding \/ stopped) /\ A \notin dead
    /\ live' = live \cup {A} /\ holding' = FALSE /\ stopped' = FALSE
    /\ UNCHANGED <<place, booked, phase, move, reported, forwarding, names, seen, standing, dead, req>>

\* B or C starts the app once it is placed there (Overlap: B, as soon as it is staged).
Start(s) ==
    /\ s \in {B, C} /\ s \notin live /\ s \notin dead
    /\ place["app"] = s \/ (Overlap /\ s = B /\ phase = "staged")
    /\ live' = live \cup {s}
    /\ UNCHANGED <<place, booked, phase, move, reported, holding, stopped, forwarding, names, seen, standing,
                   dead, req>>

\* A or B dies: its agent, its router and its apps go at once, and what its router held is lost with it.
Die(s) ==
    /\ Failures /\ s \in {A, B} /\ s \notin dead /\ standing[s] # "gone"
    /\ dead' = dead \cup {s} /\ live' = live \ {s}
    /\ IF s = A THEN holding' = FALSE /\ forwarding' = FALSE ELSE UNCHANGED <<holding, forwarding>>
    /\ req' = [r \in Requests |-> IF req[r] = Held(s) THEN "lost" ELSE req[r]]
    /\ UNCHANGED <<place, booked, phase, move, reported, stopped, names, seen, standing>>

(* ---- around it ---- *)

\* Another app is placed where there is room.
PlaceOther ==
    /\ place["other"] = None
    /\ \E s \in Servers : RoomOn(s) /\ place' = [place EXCEPT !["other"] = s]
    /\ UNCHANGED <<booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, standing, dead, req>>

\* The autoscaler destroys A once it is drained, runs nothing, is booked onto by nothing and has stopped forwarding
\* (EarlyDestroy: while it still does).
Destroy ==
    /\ standing[A] = "draining"
    /\ \A x \in Apps : place[x] # A
    /\ booked # A
    /\ (~forwarding /\ ~holding) \/ EarlyDestroy
    /\ standing' = [standing EXCEPT ![A] = "gone"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, dead, req>>

\* A person stops the drain (`weft servers undrain`): A takes apps again, at any point of the move. The move under way
\* goes on to its end, and nothing more is booked off A.
Undrain ==
    /\ standing[A] = "draining"
    /\ standing' = [standing EXCEPT ![A] = "active"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen, dead, req>>

\* The team provisions its marketplace service on A or B, where the room is short, in one step with the look for it. It
\* stays there: no drain moves it and no failover starts it elsewhere.
Provision ==
    /\ HasService /\ service = None /\ UNCHANGED apps
    /\ \E s \in {A, B} : RoomOn(s) /\ service' = s

\* The team deletes it, and what it held is free.
DeleteService == service # None /\ service' = None /\ UNCHANGED apps

(* ---- requests ---- *)

\* A request reaches server s, one a resolver may send it to (one sent to a dead server is lost on the way, until
\* the names move off it). B's or C's router holds a request for an app placed on it that is not running yet, as
\* during a wake; A's holds only as its part in the move asks.
Arrive(r, s) ==
    /\ req[r] = "new" /\ s \in seen /\ s \notin dead
    /\ req' = [req EXCEPT ![r] =
            IF standing[s] = "gone" THEN "failed"
            ELSE IF s \in live THEN "served"
            ELSE IF s = A /\ forwarding /\ B \in live THEN "served"
            ELSE IF s = A /\ (holding \/ forwarding) THEN Held(A)
            ELSE IF s # A /\ place["app"] = s THEN Held(s)
            ELSE "failed"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen,
                   standing, dead>>

\* A held request is served: by A running the app again, by B through A's forwarding, or by its own server.
Release(r) ==
    /\ \/ req[r] = Held(A) /\ (A \in live \/ (forwarding /\ B \in live)) /\ standing[A] # "gone"
       \/ \E s \in {B, C} : req[r] = Held(s) /\ s \in live
    /\ req' = [req EXCEPT ![r] = "served"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen,
                   standing, dead>>

\* A held request waited as long as a wake may: a retryable 503.
GiveUp(r) ==
    /\ req[r] \in {Held(s) : s \in Servers}
    /\ req' = [req EXCEPT ![r] = "retry"]
    /\ UNCHANGED <<place, booked, phase, move, reported, live, holding, stopped, forwarding, names, seen,
                   standing, dead>>

OfApps ==
    \/ Book \/ Stage \/ Cancel \/ Switch \/ Running \/ PointNames \/ Forgotten \/ EndWindow \/ FailoverCancel
    \/ FailoverCancelSwitched
    \/ Hold \/ Stop \/ Report \/ Restart \/ PlaceOther \/ Destroy \/ Undrain
    \/ \E s \in Servers : Start(s) \/ Die(s)
    \/ \E x \in Apps, t \in Servers : FailOver(x, t)
    \/ \E r \in Requests : (\E s \in Servers : Arrive(r, s)) \/ Release(r) \/ GiveUp(r)

Next == (OfApps /\ UNCHANGED service) \/ Provision \/ DeleteService

\* Every step but a cancellation by the moves loop, a death, a placement, what the team does to its service and a
\* request's arrival or giving up is taken once it can be.
Fairness ==
    /\ WF_apps(Book) /\ WF_apps(Stage) /\ WF_apps(Switch) /\ WF_apps(Running) /\ WF_apps(PointNames)
    /\ WF_apps(Forgotten) /\ WF_apps(EndWindow) /\ WF_apps(Hold) /\ WF_apps(Stop) /\ WF_apps(Report)
    /\ WF_apps(Restart) /\ WF_apps(FailoverCancel)
    /\ \A s \in Servers : WF_apps(Start(s))
    /\ \A x \in Apps : WF_apps(\E t \in Servers : FailOver(x, t))
    /\ \A r \in Requests : WF_apps(Release(r))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold ---- *)

\* The app never runs on two servers.
OneLiveInstance == Cardinality(live) <= 1

\* No request is refused or lost while no server has died: each is served, held, or told to retry. (Around a
\* death, what reaches the server that died, or a router whose app went elsewhere in the failover, may fail.)
NoneFailed == dead = {} => \A r \in Requests : req[r] \notin {"failed", "lost"}

\* No server holds more than it has room for: its apps, and the service.
RoomKept ==
    \A s \in Servers : Cardinality({x \in Apps : place[x] = s}) + (IF service = s THEN 1 ELSE 0) <= Cap(s)

\* The app runs only where it is placed, and nothing is placed on a server that is gone.
LiveWherePlaced == \A s \in live : place["app"] = s
NothingOnGone == \A x \in Apps : place[x] = None \/ standing[place[x]] # "gone"

\* A move that has switched or started has the app placed on its target, and one that is booked or staged has it
\* where it was.
PhaseFollowsPlacement ==
    /\ phase \in {"switched", "started"} => place["app"] = B
    /\ phase \in {"booked", "staged"} => place["app"] = A

\* The move's phase changes only by the table, a new move starts booked, and a move is done only with the app
\* placed on its target.
StepsInTable ==
    [][/\ move' # move => phase' = "booked"
       /\ (move' = move /\ phase' # phase) => \E t \in Transitions : t[1] = phase /\ t[3] = phase'
       /\ phase' = "done" /\ phase # "done" => place'["app"] = B]_vars

\* A move that is booked ends: done, or cancelled.
MoveEnds == phase = "booked" ~> phase \in {"done", "cancelled"}

\* A held request is answered: served, told to retry, or refused or lost around a death.
HeldAnswered ==
    \A r \in Requests : req[r] \in {Held(s) : s \in Servers} ~> req[r] \in {"served", "retry", "failed", "lost"}

\* After a move is cancelled, the app runs where it is placed, or another move has begun.
RunsAgain == phase = "cancelled" ~> (place["app"] \in live \/ phase # "cancelled")

\* An app placed on a server that died runs again on one that did not.
Recovers == \A x \in Apps : place[x] \in dead ~> place[x] \notin dead
AppRecovers == place["app"] \in dead ~> (place["app"] \notin dead /\ place["app"] \in live)
=============================================================================
