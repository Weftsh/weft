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
(* moved, and its server never drained.                                    *)
(*                                                                         *)
(* A marketplace service is on one server and never moves: `services` has  *)
(* the servers with one or more. One comes to an active server (what it    *)
(* asks of its room is `Placement`'s) and is deleted at any time. The      *)
(* autoscaler neither drains nor destroys such a server. A person may      *)
(* drain it, which is here only for the servers in `Served`:               *)
(* `UnroutedMoves` has what a person's drain asks, `WhoDrains` whose it is. *)
(*                                                                         *)
(* Naive = TRUE applies a decision as it was made, without the re-check.   *)
(* UncheckedRelieve = TRUE re-checks every decision but a relief, which    *)
(* moves its app wherever it was decided to go.                            *)
(* UncheckedLabel = TRUE re-checks everything again but whether a relief's *)
(* target still takes the app's kind.                                      *)
(* UncheckedOnly = TRUE re-checks everything again but whether an app that *)
(* would move, or whose server would drain, has its only build there.      *)
(* `UncheckedServices` has the kinds of decision, a drain or a destroy,    *)
(* that are re-checked but for the services on their server.               *)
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
    Served,     \* servers that may have a marketplace service, and that a person may drain
    Stuck,      \* apps whose even-out moves may be cancelled every time
    Naive,
    UncheckedRelieve,
    UncheckedLabel,
    UncheckedOnly,
    UncheckedServices,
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
    services,   \* the servers with a marketplace service on them
    pending     \* pending[i]: the decision instance i has made and not yet applied

vars == <<srv, takes, where, booked, rested, only, services, pending>>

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

\* The policy's structural guards but the label's, the only builds' and the services'.
ValidButThree(d) ==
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

\* No service is on a server the decision would drain or destroy.
LeavesServices(d) == d.kind \in {"drain", "destroy"} => d.target \notin services

\* The policy's structural guards, and the apply-time re-check.
ValidButServices(d) == ValidButThree(d) /\ TakesItsKind(d) /\ LeavesOnlyBuilds(d)
Valid(d) == ValidButServices(d) /\ LeavesServices(d)

Init ==
    /\ srv = [s \in Servers |-> IF s = First THEN "active" ELSE "absent"]
    /\ takes = [s \in Servers |-> Kinds]
    /\ where = [a \in Apps |-> None]
    /\ booked = [a \in Apps |-> None]
    /\ rested = {}
    /\ only = {}
    /\ services = {}
    /\ pending = [i \in Scalers |-> Idle]

Decide(i) ==
    /\ pending[i] = Idle
    /\ \E d \in Decisions : d.kind # "even" /\ Valid(d) /\ pending' = [pending EXCEPT ![i] = d]
    /\ UNCHANGED <<srv, takes, where, booked, rested, only, services>>

\* Of the apps that would even two servers out, the first in order is taken.
DecideEven(i, a) ==
    /\ pending[i] = Idle
    /\ \E s, t \in Servers :
        /\ MayEven(a, s, t)
        /\ \A b \in Apps : MayEven(b, s, t) => Order[a] <= Order[b]
        /\ pending' = [pending EXCEPT ![i] = [kind |-> "even", target |-> s, app |-> a, to |-> t]]
    /\ UNCHANGED <<srv, takes, where, booked, rested, only, services>>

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
                   \/ UncheckedLabel /\ ValidButThree(d) /\ LeavesOnlyBuilds(d) /\ LeavesServices(d)
                   \/ UncheckedOnly /\ ValidButThree(d) /\ TakesItsKind(d) /\ LeavesServices(d)
                   \/ d.kind \in UncheckedServices /\ ValidButServices(d)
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
       /\ UNCHANGED <<only, services>>

\* An even-out move's app is handed over: it runs on the target. A target that began to drain meanwhile, or that a person
\* labelled for other apps, still gets it, as with any booked move (decisions 0071 and 0093). One
\* deployed from a folder meanwhile does not go: the target cannot get that build, so its move is cancelled.
Switch(a) ==
    /\ booked[a] # None /\ a \notin only
    /\ where' = [where EXCEPT ![a] = booked[a]]
    /\ booked' = [booked EXCEPT ![a] = None]
    /\ rested' = RestedAfter("moved", a)
    /\ UNCHANGED <<srv, takes, only, services, pending>>

\* It is cancelled instead: the target could not get the build, stopped calling in, or took too long.
Cancel(a) ==
    /\ booked[a] # None
    /\ booked' = [booked EXCEPT ![a] = None]
    /\ rested' = RestedAfter("cancelled", a)
    /\ UNCHANGED <<srv, takes, where, only, services, pending>>

\* 24 hours have passed since app a moved, or its move was cancelled.
Rest(a) ==
    /\ a \in rested
    /\ rested' = rested \ {a}
    /\ UNCHANGED <<srv, takes, where, booked, only, services, pending>>

\* cloud-init has installed the agent and it has dialled in.
Boot(s) ==
    /\ srv[s] = "provisioning"
    /\ srv' = [srv EXCEPT ![s] = "active"]
    /\ UNCHANGED <<takes, where, booked, rested, only, services, pending>>

\* A person says which kinds of app a server takes, once it has called in, whatever runs on it and whatever has been
\* decided about it.
Label(s, kinds) ==
    /\ srv[s] \in {"active", "draining"}
    /\ takes' = [takes EXCEPT ![s] = kinds]
    /\ UNCHANGED <<srv, where, booked, rested, only, services, pending>>

Place(a, s) ==
    /\ where[a] = None
    /\ srv[s] = "active" /\ Takes(s, a)
    /\ where' = [where EXCEPT ![a] = s]
    /\ UNCHANGED <<srv, takes, booked, rested, only, services, pending>>

\* Move an app off a draining server: restore it from its snapshot on an active one.
Move(a, t) ==
    /\ where[a] # None
    /\ srv[where[a]] = "draining"
    /\ srv[t] = "active" /\ Takes(t, a) /\ OutOfTheWay(a, {where[a], t}) /\ a \notin only
    /\ where' = [where EXCEPT ![a] = t]
    /\ rested' = RestedAfter("moved", a)
    /\ UNCHANGED <<srv, takes, booked, only, services, pending>>

\* A placed app is deployed again, from a folder or from a commit, or the team connects its bucket or lets go of it: its
\* server has its only build from now on, or no longer.
Deploy(a) ==
    /\ a \in Foldered /\ where[a] # None
    /\ only' = IF a \in only THEN only \ {a} ELSE only \cup {a}
    /\ UNCHANGED <<srv, takes, where, booked, rested, services, pending>>

\* A marketplace service is put on a server.
Serve(s) ==
    /\ s \in Served \ services /\ srv[s] = "active"
    /\ services' = services \cup {s}
    /\ UNCHANGED <<srv, takes, where, booked, rested, only, pending>>

\* The last one there is deleted, however its server stands.
Delete(s) ==
    /\ s \in services
    /\ services' = services \ {s}
    /\ UNCHANGED <<srv, takes, where, booked, rested, only, pending>>

\* A person drains a server, whether or not a service is on it, beside another active one.
PersonDrains(s) ==
    /\ s \in Served /\ srv[s] = "active" /\ Cardinality(Active) > 1
    /\ srv' = [srv EXCEPT ![s] = "draining"]
    /\ UNCHANGED <<takes, where, booked, rested, only, services, pending>>

Next ==
    \/ \E i \in Scalers : Decide(i) \/ Apply(i) \/ \E a \in Apps : DecideEven(i, a)
    \/ \E a \in Apps : Switch(a) \/ Cancel(a) \/ Rest(a) \/ Deploy(a)
    \/ \E s \in Servers : Boot(s) \/ \E kinds \in SUBSET Kinds : Label(s, kinds)
    \/ \E a \in Apps, s \in Servers : Place(a, s) \/ Move(a, s)
    \/ \E s \in Served : Serve(s) \/ Delete(s) \/ PersonDrains(s)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A i \in Scalers : WF_vars(Apply(i))
    /\ \A s \in Servers : WF_vars(Boot(s))
    /\ \A a \in Apps : WF_vars(\E s \in Servers : Place(a, s))

\* The pool once it has settled: from here on no app comes or goes, no relief is decided, and no server is added, drained,
\* put back or destroyed. Whatever was going on before may have left any app on any server or on none, a move booked, and
\* a decision to even out not yet applied. A person may go on changing labels, and deploying what is there. Evening out asks
\* nothing about services, so none comes or goes.
SettledInit ==
    /\ srv = [s \in Servers |-> "active"]
    /\ takes \in [Servers -> SUBSET Kinds]
    /\ where \in [Apps -> Servers \cup {None}]
    /\ booked \in {[a \in Apps |-> IF a = moving /\ where[a] \notin {None, s} THEN s ELSE None] : moving \in Apps, s \in Servers}
    /\ rested \in SUBSET Apps
    /\ only \in SUBSET {a \in Foldered : where[a] # None}
    /\ services \in SUBSET Served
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
=============================================================================
