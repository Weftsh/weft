----------------------------- MODULE Autoscaler -----------------------------
(***************************************************************************)
(* The server pool under autoscaling (crates/domain/src/autoscale.rs).      *)
(*                                                                         *)
(* Several control-plane instances each read the pool, decide (scale out,  *)
(* drain, undrain, destroy, relieve a busy server by moving one of its     *)
(* apps to another active one, decision 0093, or even a full and an empty  *)
(* server out by moving an app from one to the other, decision 0246) and   *)
(* apply their decision later, while the scheduler places waiting apps on  *)
(* active servers and moves apps off draining ones. The policy's           *)
(* thresholds are abstracted away: an instance may propose anything the    *)
(* policy's structural guards allow, which covers every threshold setting. *)
(* Those guards are `Valid`; the code's apply-time re-check (`still_valid`, *)
(* a compare-and-set in the store) is the same predicate evaluated again   *)
(* when the decision is applied.                                           *)
(*                                                                         *)
(* Each server takes some kinds of app (its labels, decision 0024), a new  *)
(* one all of them, and a person may change which at any time. An app only *)
(* moves to a server that takes its kind at that moment; one already there *)
(* stays when the labels change. A move lands here as it is booked, which  *)
(* is when the store reads the labels: `Moves` has the steps after that.   *)
(* Placing a waiting app is one step here: `Placement` has its races.      *)
(*                                                                         *)
(* A move that evens servers out has two steps here, since it may be       *)
(* cancelled between them: booked, it holds room on its target while its   *)
(* app stays where it was; switched, the app is there. An app is of size   *)
(* one, and a server is as full as the share of its room that is held. The *)
(* other ways an app gets to a server ask nothing about room here, which   *)
(* is more than the code allows them. `rested` is the 24 hours: an app is  *)
(* in it once it moved or its move was cancelled, and leaves it at any     *)
(* time after. The apps' order is which of them the rule takes first.      *)
(*                                                                         *)
(* An app deployed from a folder, in a team with no bucket, has its only   *)
(* build on the server it runs on (decision 0071): `only`. A placed app    *)
(* may become one at any time, by a deploy or by the bucket going, and be  *)
(* one no more by the next. No other server can run it, so it is never     *)
(* moved, and its server never drained. A person's drain is not here:      *)
(* `UnroutedMoves` has what a drain asks.                                  *)
(*                                                                         *)
(* Naive = TRUE applies a decision as it was made, without the re-check.   *)
(* UncheckedRelieve = TRUE re-checks every decision but a relief, which    *)
(* moves its app wherever it was decided to go.                            *)
(* UncheckedLabel = TRUE re-checks everything again but whether a relief's *)
(* target still takes the app's kind.                                      *)
(* UncheckedOnly = TRUE re-checks everything again but whether an app that *)
(* would move, or whose server would drain, has its only build there.      *)
(* EvenWhatever = TRUE evens out whenever the other server is emptier.     *)
(* UncheckedEven = TRUE books an even-out move as it was decided.          *)
(* `Rests` without "cancelled" takes an app again at once after its move   *)
(* was cancelled. Empty, no app ever rests, which only allows more moves:  *)
(* what never happens then never happens with rests either.                *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS
    Servers,    \* server ids the provider may hand out
    Apps,       \* apps that need a server
    Kinds,      \* the kinds of app a server may take: production, previews
    KindOf,     \* KindOf[a]: which kind app a is
    Scalers,    \* control-plane instances running the autoscaler
    Max,        \* the admin's limit: most servers in the account
    First,      \* the server the team starts with
    Room,       \* Room[s]: how many apps server s has the memory for
    Order,      \* Order[a]: of the apps that may even two servers out, the one with the lowest goes
    Foldered,   \* apps that may be deployed from a folder, and have their only build where they run
    Stuck,      \* apps whose even-out moves may be cancelled every time
    Naive,
    UncheckedRelieve,
    UncheckedLabel,
    UncheckedOnly,
    EvenWhatever,
    UncheckedEven,
    Rests       \* after what an app is not taken to even out for 24 hours: it "moved", its move was "cancelled"

VARIABLES
    srv,        \* srv[s]: "absent", "provisioning", "active" or "draining"
    takes,      \* takes[s]: the kinds of app server s takes; none, for one that only builds
    where,      \* where[a]: the server app a runs on, or None while it waits
    booked,     \* booked[a]: the server app a is moving to, to even servers out, or None
    rested,     \* the apps that moved, or whose even-out move was cancelled, in the last 24 hours
    only,       \* the apps with their only build on the server they run on
    pending     \* pending[i]: the decision instance i has made and not yet applied

vars == <<srv, takes, where, booked, rested, only, pending>>

None == "none"
Idle == [kind |-> "none", target |-> None, app |-> None, to |-> None]
Decisions ==
    {[kind |-> "out", target |-> None, app |-> None, to |-> None]}
    \cup [kind : {"drain", "undrain", "destroy"}, target : Servers, app : {None}, to : {None}]
    \cup [kind : {"relieve", "even"}, target : Servers, app : Apps, to : Servers]

Size == Cardinality({s \in Servers : srv[s] # "absent"})
Active == {s \in Servers : srv[s] = "active"}
Hosts(s) == \E a \in Apps : s \in {where[a], booked[a]}
Takes(s, a) == KindOf[a] \in takes[s]

\* What server s has set aside: for the apps on it, and for those on their way to it.
HeldBy(placed, moving, s) == Cardinality({a \in Apps : s \in {placed[a], moving[a]}})
Held(s) == HeldBy(where, booked, s)

\* No even-out move that is booked is of this app, or leaves or takes to one of these servers: the store books no other
\* move then (decision 0071).
OutOfTheWay(a, servers) ==
    booked[a] = None /\ \A b \in Apps : booked[b] # None => {where[b], booked[b]} \cap servers = {}

\* Server s is at least 30 percentage points fuller than t.
Apart(s, t) == 100 * Held(s) * Room[t] >= 100 * Held(t) * Room[s] + 30 * Room[s] * Room[t]

\* With one app more on t and one less on s, t would not be the fuller.
NotTooFar(s, t) == (Held(t) + 1) * Room[s] + Room[t] <= Held(s) * Room[t]

\* App a, on server s, would even s and t out, were it not resting and no other move under way.
Evens(a, s, t) ==
    /\ where[a] = s /\ srv[s] = "active" /\ srv[t] = "active" /\ t # s /\ Takes(t, a)
    /\ Held(t) < Room[t]
    /\ IF EvenWhatever THEN Held(t) * Room[s] < Held(s) * Room[t] ELSE Apart(s, t) /\ NotTooFar(s, t)

\* The apps resting once app a moved, or its move was cancelled.
RestedAfter(what, a) == IF what \in Rests THEN rested \cup {a} ELSE rested

\* One such move at a time, of an app that has rested.
MayEvenButOnly(a, s, t) == Evens(a, s, t) /\ a \notin rested /\ \A b \in Apps : booked[b] = None
MayEven(a, s, t) == MayEvenButOnly(a, s, t) /\ a \notin only

\* The policy's structural guards but the label's and the only builds'.
ValidButBoth(d) ==
    CASE d.kind = "out" -> Size < Max
      [] d.kind = "drain" -> srv[d.target] = "active" /\ Cardinality(Active) > 1
      [] d.kind = "undrain" -> srv[d.target] = "draining"
      [] d.kind = "destroy" -> srv[d.target] = "draining" /\ ~Hosts(d.target)
      [] d.kind = "relieve" ->
            /\ srv[d.target] = "active" /\ where[d.app] = d.target
            /\ srv[d.to] = "active" /\ d.to # d.target
            /\ OutOfTheWay(d.app, {d.target, d.to})
      [] d.kind = "even" -> MayEvenButOnly(d.app, d.target, d.to)

TakesItsKind(d) == d.kind = "relieve" => Takes(d.to, d.app)

\* No app the decision would move, or whose server it would drain, has its only build there.
LeavesOnlyBuilds(d) ==
    CASE d.kind = "drain" -> \A a \in only : where[a] # d.target
      [] d.kind \in {"relieve", "even"} -> d.app \notin only
      [] OTHER -> TRUE

\* The policy's structural guards, and the apply-time re-check.
Valid(d) == ValidButBoth(d) /\ TakesItsKind(d) /\ LeavesOnlyBuilds(d)

Init ==
    /\ srv = [s \in Servers |-> IF s = First THEN "active" ELSE "absent"]
    /\ takes = [s \in Servers |-> Kinds]
    /\ where = [a \in Apps |-> None]
    /\ booked = [a \in Apps |-> None]
    /\ rested = {}
    /\ only = {}
    /\ pending = [i \in Scalers |-> Idle]

Decide(i) ==
    /\ pending[i] = Idle
    /\ \E d \in Decisions : d.kind # "even" /\ Valid(d) /\ pending' = [pending EXCEPT ![i] = d]
    /\ UNCHANGED <<srv, takes, where, booked, rested, only>>

\* Of the apps that would even two servers out, the first in order is taken.
DecideEven(i, a) ==
    /\ pending[i] = Idle
    /\ \E s, t \in Servers :
        /\ MayEven(a, s, t)
        /\ \A b \in Apps : MayEven(b, s, t) => Order[a] <= Order[b]
        /\ pending' = [pending EXCEPT ![i] = [kind |-> "even", target |-> s, app |-> a, to |-> t]]
    /\ UNCHANGED <<srv, takes, where, booked, rested, only>>

Effect(d) ==
    CASE d.kind = "out" ->
            IF \E s \in Servers : srv[s] = "absent"
            THEN \E s \in Servers : srv[s] = "absent" /\ srv' = [srv EXCEPT ![s] = "provisioning"]
            ELSE UNCHANGED srv
      [] d.kind = "drain" -> srv' = [srv EXCEPT ![d.target] = "draining"]
      [] d.kind = "undrain" -> srv' = [srv EXCEPT ![d.target] = "active"]
      [] d.kind = "destroy" -> srv' = [srv EXCEPT ![d.target] = "absent"]

\* A relief moves its app (the store books the move only onto an active server that takes the app's kind, decision
\* 0071), an even-out move is booked, and every other decision changes the servers alone. A destroyed server's id comes
\* back as a new server, which takes every kind.
Apply(i) ==
    LET d == pending[i]
        checked == \/ Naive
                   \/ UncheckedRelieve /\ d.kind = "relieve"
                   \/ UncheckedLabel /\ ValidButBoth(d) /\ LeavesOnlyBuilds(d)
                   \/ UncheckedOnly /\ ValidButBoth(d) /\ TakesItsKind(d)
                   \/ UncheckedEven /\ d.kind = "even"
                   \/ Valid(d)
        moves == checked /\ d.app # None /\ where[d.app] \notin {None, d.to}
    IN /\ d # Idle
       /\ CASE d.kind = "relieve" ->
                 /\ where' = IF moves THEN [where EXCEPT ![d.app] = d.to] ELSE where
                 /\ rested' = IF moves THEN RestedAfter("moved", d.app) ELSE rested
                 /\ UNCHANGED <<srv, takes, booked>>
            [] d.kind = "even" ->
                 /\ booked' = IF moves THEN [booked EXCEPT ![d.app] = d.to] ELSE booked
                 /\ UNCHANGED <<srv, takes, where, rested>>
            [] OTHER ->
                 /\ IF checked THEN Effect(d) ELSE UNCHANGED srv
                 /\ takes' = IF checked /\ d.kind = "destroy" THEN [takes EXCEPT ![d.target] = Kinds] ELSE takes
                 /\ UNCHANGED <<where, booked, rested>>
       /\ pending' = [pending EXCEPT ![i] = Idle]
       /\ UNCHANGED only

\* An even-out move's app is handed over: it runs on the target. A target that began to drain meanwhile, or that a person
\* labelled for other apps, still gets it, as with any booked move (decisions 0071 and 0093). One
\* deployed from a folder meanwhile does not go: the target cannot get that build, so its move is cancelled.
Switch(a) ==
    /\ booked[a] # None /\ a \notin only
    /\ where' = [where EXCEPT ![a] = booked[a]]
    /\ booked' = [booked EXCEPT ![a] = None]
    /\ rested' = RestedAfter("moved", a)
    /\ UNCHANGED <<srv, takes, only, pending>>

\* It is cancelled instead: the target could not get the build, stopped calling in, or took too long.
Cancel(a) ==
    /\ booked[a] # None
    /\ booked' = [booked EXCEPT ![a] = None]
    /\ rested' = RestedAfter("cancelled", a)
    /\ UNCHANGED <<srv, takes, where, only, pending>>

\* 24 hours have passed since app a moved, or its move was cancelled.
Rest(a) ==
    /\ a \in rested
    /\ rested' = rested \ {a}
    /\ UNCHANGED <<srv, takes, where, booked, only, pending>>

\* cloud-init has installed the agent and it has dialled in.
Boot(s) ==
    /\ srv[s] = "provisioning"
    /\ srv' = [srv EXCEPT ![s] = "active"]
    /\ UNCHANGED <<takes, where, booked, rested, only, pending>>

\* A person says which kinds of app a server takes, once it has called in, whatever runs on it and whatever has been
\* decided about it.
Label(s, kinds) ==
    /\ srv[s] \in {"active", "draining"}
    /\ takes' = [takes EXCEPT ![s] = kinds]
    /\ UNCHANGED <<srv, where, booked, rested, only, pending>>

Place(a, s) ==
    /\ where[a] = None
    /\ srv[s] = "active" /\ Takes(s, a)
    /\ where' = [where EXCEPT ![a] = s]
    /\ UNCHANGED <<srv, takes, booked, rested, only, pending>>

\* Move an app off a draining server: restore it from its snapshot on an active one.
Move(a, t) ==
    /\ where[a] # None
    /\ srv[where[a]] = "draining"
    /\ srv[t] = "active" /\ Takes(t, a) /\ OutOfTheWay(a, {where[a], t}) /\ a \notin only
    /\ where' = [where EXCEPT ![a] = t]
    /\ rested' = RestedAfter("moved", a)
    /\ UNCHANGED <<srv, takes, booked, only, pending>>

\* A placed app is deployed again, from a folder or from a commit, or the team connects its bucket or lets go of it: its
\* server has its only build from now on, or no longer.
Deploy(a) ==
    /\ a \in Foldered /\ where[a] # None
    /\ only' = IF a \in only THEN only \ {a} ELSE only \cup {a}
    /\ UNCHANGED <<srv, takes, where, booked, rested, pending>>

Next ==
    \/ \E i \in Scalers : Decide(i) \/ Apply(i) \/ \E a \in Apps : DecideEven(i, a)
    \/ \E a \in Apps : Switch(a) \/ Cancel(a) \/ Rest(a) \/ Deploy(a)
    \/ \E s \in Servers : Boot(s) \/ \E kinds \in SUBSET Kinds : Label(s, kinds)
    \/ \E a \in Apps, s \in Servers : Place(a, s) \/ Move(a, s)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A i \in Scalers : WF_vars(Apply(i))
    /\ \A s \in Servers : WF_vars(Boot(s))
    /\ \A a \in Apps : WF_vars(\E s \in Servers : Place(a, s))

\* The pool once it has settled: from here on no app comes or goes, no relief is decided, and no server is added, drained,
\* put back or destroyed. Whatever was going on before may have left any app on any server or on none, a move booked, and
\* a decision to even out not yet applied. A person may go on changing labels, and deploying what is there.
SettledInit ==
    /\ srv = [s \in Servers |-> "active"]
    /\ takes \in [Servers -> SUBSET Kinds]
    /\ where \in [Apps -> Servers \cup {None}]
    /\ booked \in {[a \in Apps |-> IF a = moving /\ where[a] \notin {None, s} THEN s ELSE None] : moving \in Apps, s \in Servers}
    /\ rested \in SUBSET Apps
    /\ only \in SUBSET {a \in Foldered : where[a] # None}
    /\ pending \in [Scalers -> {Idle} \cup {d \in Decisions : d.kind = "even" /\ d.to # d.target}]

SettledNext ==
    \/ \E i \in Scalers : Apply(i) \/ \E a \in Apps : DecideEven(i, a)
    \/ \E a \in Apps : Switch(a) \/ Cancel(a) \/ Rest(a) \/ Deploy(a)
    \/ \E s \in Servers, kinds \in SUBSET Kinds : Label(s, kinds)

\* Instance i books app a's even-out move, still valid as it is applied.
BookEven(i, a) == pending[i].kind = "even" /\ pending[i].app = a /\ Valid(pending[i]) /\ Apply(i)

\* The last two say how looks and days pass: a look comes every half minute and an app rests 24 hours, so an app whose
\* turn comes round again and again is taken in the end, and its move is not cancelled every time unless it is `Stuck`.
\* A day may still end between any two steps.
SettledSpec ==
    /\ SettledInit
    /\ [][SettledNext]_vars
    /\ \A i \in Scalers : WF_vars(Apply(i))
    /\ \A a \in Apps : WF_vars(Switch(a) \/ Cancel(a)) /\ WF_vars(Rest(a))
    /\ \A a \in Apps : SF_vars(\E i \in Scalers : DecideEven(i, a)) /\ SF_vars(\E i \in Scalers : BookEven(i, a))
    /\ \A a \in Apps \ Stuck : SF_vars(Switch(a))

-----------------------------------------------------------------------------
TypeOK ==
    /\ srv \in [Servers -> {"absent", "provisioning", "active", "draining"}]
    /\ takes \in [Servers -> SUBSET Kinds]
    /\ where \in [Apps -> Servers \cup {None}]
    /\ booked \in [Apps -> Servers \cup {None}]
    /\ rested \in SUBSET Apps
    /\ only \in SUBSET {a \in Foldered : where[a] # None}
    /\ pending \in [Scalers -> Decisions \cup {Idle}]

\* Never runs more servers than the account's max.
NeverOverMax == Size <= Max

\* Never destroys a server that still hosts an app: every placed app is on a server that exists, and so is every one
\* that is moving on its way to one.
AppsOnLiveServers ==
    \A a \in Apps : \A s \in {where[a], booked[a]} \ {None} : srv[s] \in {"active", "draining"}

\* Scaling in never leaves the pool with nowhere to put an app.
AlwaysAnActiveServer == Active # {}

\* A scale-in and a scale-out never act on the same server at once: a server is destroyed only while it is
\* draining and empty, so an undrain or a placement that got to it first always wins.
DestroyOnlyEmptyDraining ==
    [][\A s \in Servers : (srv[s] # "absent" /\ srv'[s] = "absent") => (srv[s] = "draining" /\ ~Hosts(s))]_vars

\* In this step app a's move is booked, to even two servers out, and what a server holds after it.
Books(a) == booked'[a] \notin {None, booked[a]}
HeldAfter(s) == HeldBy(where', booked', s)

\* Never does a move, a relief's, a drain's or one that evens servers out, go to a server that does not take its app's
\* kind as it is booked.
MovesLandWhereTaken ==
    [][\A a \in Apps :
        /\ (where[a] # None /\ where'[a] \notin {None, where[a], booked[a]}) => KindOf[a] \in takes[where'[a]]
        /\ Books(a) => KindOf[a] \in takes[booked'[a]]]_vars

\* Never is such a move booked to a server that is not active, ...
EvensOntoActive == [][\A a \in Apps : Books(a) => srv[booked'[a]] = "active"]_vars

\* ... over a server's room, ...
EvensWithinRoom == [][\A a \in Apps : Books(a) => HeldAfter(booked'[a]) <= Room[booked'[a]]]_vars

\* ... or where its target would then be fuller than the server the app leaves, which gives the app's room back at the
\* switch.
EvensNeverTooFar ==
    [][\A a \in Apps : Books(a) =>
        LET s == where[a] t == booked'[a]
        IN HeldAfter(t) * Room[s] + Room[t] <= HeldAfter(s) * Room[t]]_vars

\* Never does an app leave the one server that has its build, nor is a move to even servers out booked for it, ...
OnlyBuildsStay == [][\A a \in only : where'[a] = where[a] /\ ~Books(a)]_vars

\* ... and never does the autoscaler drain that server.
NoDrainOfOnlyBuilds ==
    [][\A s \in Servers : (srv[s] = "active" /\ srv'[s] = "draining") => \A a \in only : where[a] # s]_vars

\* Every app waiting for a server gets one, unless a person leaves no active server that takes its kind.
WaitingAppsArePlaced ==
    \A a \in Apps : where[a] = None ~> (where[a] # None \/ ~\E s \in Active : Takes(s, a))

\* Once the pool has settled, evening out comes to an end: from some point on no app changes server.
EvensStop == <>[][where' = where]_vars

\* And it gets there: with no move under way, no app is for ever one that would even two servers out, but one whose moves
\* are always cancelled, or whose only build is where it runs.
EvensOut ==
    \A a \in Apps \ Stuck :
        []<>(/\ \A b \in Apps : booked[b] = None
             /\ (a \in only \/ ~\E s, t \in Servers : Evens(a, s, t)))
=============================================================================
