------------------------------ MODULE WhoDrains ------------------------------
(***************************************************************************)
(* Whose drain of a server it is (decision 1459): a person's, which moves  *)
(* every app, or the autoscaler's, which moves no production a custom      *)
(* domain pins and gives the drain up there. An app may leave the server   *)
(* for more memory at any time, which empties nothing, and one may have    *)
(* left it long ago to relieve it. `Moves` has the steps of one move.      *)
(*                                                                         *)
(* The server's row says who began its drain, written by the               *)
(* compare-and-set that begins it (`stand`). A person who drains a server  *)
(* that drains already takes the drain over. The autoscaler's              *)
(* compare-and-set refuses while an app leaves for memory, and, where it   *)
(* would stop a drain, one that is a person's by then.                     *)
(*                                                                         *)
(* Each control plane does one thing at a time, in steps the others come   *)
(* between: the autoscaler looks at the server, then stands it draining    *)
(* (`drain_for`); a turn of the loop reads who drains it (`cause_of`),     *)
(* then books the next app's move or stops the drain (`next`). A person's  *)
(* drain is one step here: `drain_for` tries again once where the server   *)
(* began to drain under it, and one stopped under both came first.         *)
(* That the team's last active server is kept is Autoscaler's.             *)
(*                                                                         *)
(* `whose` is the history the claims read, and no rule does: whose drain   *)
(* it is by what each did. `untold` is whether a drain was ever taken for  *)
(* another's, `beside` whether the autoscaler began one while an app left  *)
(* for memory.                                                             *)
(*                                                                         *)
(* Each flag is a version the checks must catch:                           *)
(*   Guesses     who drains it is the cause of the newest move off it but  *)
(*               for memory, or a person: a relief of long ago speaks      *)
(*   LooksFirst  the autoscaler looks for a move for memory, then stands   *)
(*   TakesBack   it stands whatever leaves, looks after, and stands the    *)
(*               server active again                                       *)
(*   Unsaid      a person's drain of a draining server writes nothing      *)
(*   StopsAny    the autoscaler's turn stops the drain whoever's it is     *)
(*   CancelsAny  the autoscaler's move, cancelled, stops it as well        *)
(***************************************************************************)
EXTENDS FiniteSets

CONSTANTS Planes, Guesses, LooksFirst, TakesBack, Unsaid, StopsAny, CancelsAny

None == "none"
Person == "person"
Scaler == "autoscaler"
Memory == "memory"
Apps == {"pinned", "plain"}
Idle == [at |-> "idle", cause |-> None]
Still == [app |-> None, cause |-> None]

VARIABLES
    standing,   \* "active" or "draining"
    by,         \* who began the drain, as the server's row says it
    on,         \* the apps placed on the server
    leaving,    \* the move under way off it: its app and its cause
    newest,     \* the cause of the newest move off it but for memory
    plane,      \* plane[p]: what control plane p is about to do, and the cause it goes by
    whose, untold, beside

vars == <<standing, by, on, leaving, newest, plane, whose, untold, beside>>

TypeOK ==
    /\ standing \in {"active", "draining"}
    /\ by \in {None, Person, Scaler} /\ whose \in {None, Person, Scaler}
    /\ on \subseteq Apps
    /\ leaving \in [app : Apps, cause : {Person, Scaler, Memory}] \cup {Still}
    /\ newest \in {None, Person, Scaler}
    /\ plane \in [Planes -> [at : {"idle", "looked", "stood", "turn"}, cause : {None, Person, Scaler}]]
    /\ untold \in BOOLEAN /\ beside \in BOOLEAN

Init ==
    /\ standing = "active" /\ by = None /\ on = Apps /\ leaving = Still /\ newest = None
    /\ plane = [p \in Planes |-> Idle]
    /\ whose = None /\ untold = FALSE /\ beside = FALSE

Goes(p, at, cause) == plane' = [plane EXCEPT ![p] = [at |-> at, cause |-> cause]]
ForMemory == leaving.cause = Memory

Stops ==
    /\ standing' = "active" /\ by' = None /\ whose' = None

(* ---- moves ---- *)

\* A deploy needs more memory than the server has left; or the autoscaler relieves the server, busy, of one app.
BookForMemory(a) ==
    /\ leaving = Still /\ a \in on
    /\ leaving' = [app |-> a, cause |-> Memory]
    /\ UNCHANGED <<standing, by, on, newest, plane, whose, untold, beside>>

Relieve(a) ==
    /\ leaving = Still /\ a \in on /\ a # "pinned" /\ standing = "active"
    /\ leaving' = [app |-> a, cause |-> Scaler] /\ newest' = Scaler
    /\ UNCHANGED <<standing, by, on, plane, whose, untold, beside>>

Arrives ==
    /\ leaving # Still
    /\ on' = on \ {leaving.app} /\ leaving' = Still
    /\ UNCHANGED <<standing, by, newest, plane, whose, untold, beside>>

\* The move is cancelled, which stops the drain it was part of (`cancel`): one for memory is part of none, and the
\* autoscaler's of none that a person took over.
Cancel ==
    /\ leaving # Still /\ leaving' = Still
    /\ IF /\ standing = "draining" /\ ~ForMemory
          /\ leaving.cause = Scaler /\ ~CancelsAny => by # Person
       THEN /\ Stops
            /\ untold' = (untold \/ (leaving.cause = Scaler /\ whose = Person))
       ELSE UNCHANGED <<standing, by, whose, untold>>
    /\ UNCHANGED <<on, newest, plane, beside>>

\* An app that waits is placed on an active server.
Place(a) ==
    /\ standing = "active" /\ a \notin on /\ on' = on \cup {a}
    /\ UNCHANGED <<standing, by, leaving, newest, plane, whose, untold, beside>>

(* ---- a person ---- *)

\* Drains the server, or takes over its drain. Its first move is booked by the turn that follows.
Drain ==
    /\ whose # Person
    /\ standing' = "draining" /\ whose' = Person
    /\ by' = IF standing = "draining" /\ Unsaid THEN by ELSE Person
    /\ UNCHANGED <<on, leaving, newest, plane, untold, beside>>

Undrain ==
    /\ standing = "draining" /\ Stops
    /\ UNCHANGED <<on, leaving, newest, plane, untold, beside>>

(* ---- the autoscaler ---- *)

Look(p) ==
    /\ plane[p] = Idle /\ standing = "active" /\ (TakesBack \/ ~ForMemory)
    /\ Goes(p, "looked", Scaler)
    /\ UNCHANGED <<standing, by, on, leaving, newest, whose, untold, beside>>

\* It goes on to its first move as a turn does.
Stand(p) ==
    /\ plane[p].at = "looked"
    /\ IF standing = "active" /\ (LooksFirst \/ TakesBack \/ ~ForMemory)
       THEN /\ standing' = "draining" /\ by' = Scaler /\ whose' = Scaler
            /\ beside' = (beside \/ (ForMemory /\ ~TakesBack))
            /\ Goes(p, IF TakesBack THEN "stood" ELSE "turn", Scaler)
       ELSE /\ Goes(p, "idle", None)
            /\ UNCHANGED <<standing, by, whose, beside>>
    /\ UNCHANGED <<on, leaving, newest, untold>>

TakeBack(p) ==
    /\ plane[p].at = "stood"
    /\ IF ForMemory /\ standing = "draining"
       THEN /\ Stops /\ untold' = (untold \/ whose = Person)
            /\ Goes(p, "idle", None)
       ELSE /\ Goes(p, "turn", Scaler)
            /\ UNCHANGED <<standing, by, whose, untold>>
    /\ UNCHANGED <<on, leaving, newest, beside>>

(* ---- a turn of the loop ---- *)

Guess == IF newest = None THEN Person ELSE newest

\* Reads whose drain it is.
Turn(p) ==
    /\ plane[p] = Idle /\ standing = "draining"
    /\ LET cause == IF Guesses THEN Guess ELSE by
       IN /\ Goes(p, "turn", cause)
          /\ untold' = (untold \/ cause # whose)
    /\ UNCHANGED <<standing, by, on, leaving, newest, whose, beside>>

\* Books the next app's move: no other is under way, and the autoscaler's drain moves no pinned production.
Book(p, a) ==
    /\ plane[p].at = "turn" /\ leaving = Still /\ a \in on
    /\ plane[p].cause = Scaler => a # "pinned"
    /\ leaving' = [app |-> a, cause |-> plane[p].cause] /\ newest' = plane[p].cause
    /\ Goes(p, "idle", None)
    /\ UNCHANGED <<standing, by, on, whose, untold, beside>>

\* The next app cannot go: a domain pins it, on the autoscaler's drain, or it fits nowhere. The drain stops, but for one
\* that is a person's by now where the turn went by the autoscaler's.
Stop(p) ==
    /\ plane[p].at = "turn" /\ leaving = Still /\ on # {}
    /\ IF standing = "draining" /\ (plane[p].cause = Scaler /\ ~StopsAny => by # Person)
       THEN /\ Stops
            /\ untold' = (untold \/ (plane[p].cause = Scaler /\ whose = Person))
       ELSE UNCHANGED <<standing, by, whose, untold>>
    /\ Goes(p, "idle", None)
    /\ UNCHANGED <<on, leaving, newest, beside>>

\* Another app is leaving, or none is left: the turn does nothing. So does a control plane that restarts.
GiveUp(p) ==
    /\ plane[p] # Idle /\ Goes(p, "idle", None)
    /\ UNCHANGED <<standing, by, on, leaving, newest, whose, untold, beside>>

Next ==
    \/ \E a \in Apps : BookForMemory(a) \/ Relieve(a) \/ Place(a)
    \/ Arrives \/ Cancel \/ Drain \/ Undrain
    \/ \E p \in Planes :
          \/ Look(p) \/ Stand(p) \/ TakeBack(p) \/ Turn(p) \/ Stop(p) \/ GiveUp(p)
          \/ \E a \in Apps : Book(p, a)

\* A move ends, and a control plane whose turn could book the next app's or stop the drain does so in the end, whatever
\* deploys come between.
Fairness ==
    /\ WF_vars(Arrives \/ Cancel)
    /\ \A p \in Planes :
          /\ SF_vars(Turn(p)) /\ WF_vars(Stand(p) \/ TakeBack(p))
          /\ SF_vars(Stop(p) \/ \E a \in Apps : Book(p, a))

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold ---- *)

\* The row says whose drain it is.
SaysWhose == ~Guesses => (standing = "draining" => by = whose)
\* No drain is taken for another's: a person's is stopped by nothing of the autoscaler's, and neither goes on as the other's.
NeverAnothers == ~untold
\* The autoscaler begins no drain while an app leaves the server for memory.
BeginsNoneBeside == ~beside
\* A person's drain empties the server, or is stopped, once deploys stop asking for moves for memory: while one leaves,
\* a drain books none beside it, and nothing here bounds how many are booked and cancelled.
DrainEnds == <>[](~ForMemory) => ((whose = Person) ~> (on = {} \/ whose # Person))
==============================================================================
