-------------------------- MODULE AutoscalerClaims --------------------------
(* What is claimed of the server pool under autoscaling, whose steps are    *)
(* Autoscaler.tla's.                                                        *)
EXTENDS Autoscaler

TypeOK ==
    /\ srv \in [Servers -> {"absent", "provisioning", "active", "draining"}]
    /\ takes \in [Servers -> SUBSET Kinds]
    /\ where \in [Apps -> Servers \cup {None}]
    /\ booked \in [Apps -> Servers \cup {None}]
    /\ rested \in SUBSET Apps
    /\ only \in SUBSET {a \in Foldered : where[a] # None}
    /\ services \in SUBSET Served
    /\ pending \in [Scalers -> Decisions \cup {Idle}]

\* Never runs more servers than the account's max.
NeverOverMax == Size <= Max

\* Never destroys a server that still hosts an app: every placed app is on a server that exists, and so is every one
\* that is moving on its way to one.
AppsOnLiveServers ==
    \A a \in Apps : \A s \in {where[a], booked[a]} \ {None} : srv[s] \in {"active", "draining"}

\* Never is a service on a server that is gone.
ServicesOnLiveServers == \A s \in services : srv[s] \in {"active", "draining"}

\* Scaling in never leaves the pool with nowhere to put an app.
AlwaysAnActiveServer == Active # {}

\* A scale-in and a scale-out never act on the same server at once: a server is destroyed only while it is
\* draining and empty, of apps and of services, so an undrain or a placement that got to it first always wins.
DestroyOnlyEmptyDraining ==
    [][\A s \in Servers : (srv[s] # "absent" /\ srv'[s] = "absent") => (srv[s] = "draining" /\ ~Hosts(s) /\ s \notin services)]_vars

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

\* Never does the autoscaler drain a server that has a service. It drains by applying a decision, which changes `pending`; a
\* person's drain does not.
NoDrainOfServices ==
    [][\A s \in Servers : (srv[s] = "active" /\ srv'[s] = "draining" /\ pending' # pending) => s \notin services]_vars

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
