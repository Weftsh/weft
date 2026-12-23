----------------------------- MODULE Autoscaler -----------------------------
(***************************************************************************)
(* The server pool under autoscaling (crates/domain/src/autoscale.rs).      *)
(*                                                                         *)
(* Several control-plane instances each read the pool, decide (scale out,  *)
(* drain, undrain, destroy, or relieve a busy server by moving one of its  *)
(* apps to another active one, decision 0093) and apply their decision    *)
(* later, while the                                                       *)
(* scheduler places waiting apps on active servers and moves apps off      *)
(* draining ones. The policy's thresholds are abstracted away: an instance *)
(* may propose anything the policy's structural guards allow, which covers *)
(* every threshold setting. Those guards are `Valid`; the code's apply-time *)
(* re-check (`still_valid`, a compare-and-set in the store) is the same    *)
(* predicate evaluated again when the decision is applied.                 *)
(*                                                                         *)
(* Each server takes some kinds of app (its labels, decision 0024), a new  *)
(* one all of them, and a person may change which at any time. An app only *)
(* moves to a server that takes its kind at that moment; one already there *)
(* stays when the labels change. A move lands here as it is booked, which  *)
(* is when the store reads the labels: `Moves` has the steps after that.   *)
(* Placing a waiting app is one step here: `Placement` has its races.      *)
(*                                                                         *)
(* Naive = TRUE applies a decision as it was made, without the re-check.   *)
(* UncheckedRelieve = TRUE re-checks every decision but a relief, which    *)
(* moves its app wherever it was decided to go.                            *)
(* UncheckedLabel = TRUE re-checks everything again but whether a relief's *)
(* target still takes the app's kind.                                      *)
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
    Naive,
    UncheckedRelieve,
    UncheckedLabel

VARIABLES
    srv,        \* srv[s]: "absent", "provisioning", "active" or "draining"
    takes,      \* takes[s]: the kinds of app server s takes; none, for one that only builds
    where,      \* where[a]: the server app a runs on, or None while it waits
    pending     \* pending[i]: the decision instance i has made and not yet applied

vars == <<srv, takes, where, pending>>

None == "none"
Idle == [kind |-> "none", target |-> None, app |-> None, to |-> None]
Decisions ==
    {[kind |-> "out", target |-> None, app |-> None, to |-> None]}
    \cup [kind : {"drain", "undrain", "destroy"}, target : Servers, app : {None}, to : {None}]
    \cup [kind : {"relieve"}, target : Servers, app : Apps, to : Servers]

Size == Cardinality({s \in Servers : srv[s] # "absent"})
Active == {s \in Servers : srv[s] = "active"}
Hosts(s) == \E a \in Apps : where[a] = s
Takes(s, a) == KindOf[a] \in takes[s]

\* The policy's structural guards but the label's.
ValidButLabel(d) ==
    CASE d.kind = "out" -> Size < Max
      [] d.kind = "drain" -> srv[d.target] = "active" /\ Cardinality(Active) > 1
      [] d.kind = "undrain" -> srv[d.target] = "draining"
      [] d.kind = "destroy" -> srv[d.target] = "draining" /\ ~Hosts(d.target)
      [] d.kind = "relieve" ->
            /\ srv[d.target] = "active" /\ where[d.app] = d.target
            /\ srv[d.to] = "active" /\ d.to # d.target

\* The policy's structural guards, and the apply-time re-check.
Valid(d) == ValidButLabel(d) /\ (d.kind = "relieve" => Takes(d.to, d.app))

Init ==
    /\ srv = [s \in Servers |-> IF s = First THEN "active" ELSE "absent"]
    /\ takes = [s \in Servers |-> Kinds]
    /\ where = [a \in Apps |-> None]
    /\ pending = [i \in Scalers |-> Idle]

Decide(i) ==
    /\ pending[i] = Idle
    /\ \E d \in Decisions : Valid(d) /\ pending' = [pending EXCEPT ![i] = d]
    /\ UNCHANGED <<srv, takes, where>>

Effect(d) ==
    CASE d.kind = "out" ->
            IF \E s \in Servers : srv[s] = "absent"
            THEN \E s \in Servers : srv[s] = "absent" /\ srv' = [srv EXCEPT ![s] = "provisioning"]
            ELSE UNCHANGED srv
      [] d.kind = "drain" -> srv' = [srv EXCEPT ![d.target] = "draining"]
      [] d.kind = "undrain" -> srv' = [srv EXCEPT ![d.target] = "active"]
      [] d.kind = "destroy" -> srv' = [srv EXCEPT ![d.target] = "absent"]

\* A relief moves its app (the store books the move only onto an active server that takes the app's kind, decision
\* 0071); every other decision changes the servers alone. A destroyed server's id comes back as a new server, which
\* takes every kind.
Apply(i) ==
    LET d == pending[i]
        checked == \/ Naive
                   \/ UncheckedRelieve /\ d.kind = "relieve"
                   \/ UncheckedLabel /\ ValidButLabel(d)
                   \/ Valid(d)
    IN /\ d # Idle
       /\ IF d.kind = "relieve"
             THEN /\ IF checked /\ where[d.app] # None THEN where' = [where EXCEPT ![d.app] = d.to]
                                                     ELSE UNCHANGED where
                  /\ UNCHANGED <<srv, takes>>
             ELSE /\ IF checked THEN Effect(d) ELSE UNCHANGED srv
                  /\ takes' = IF checked /\ d.kind = "destroy" THEN [takes EXCEPT ![d.target] = Kinds] ELSE takes
                  /\ UNCHANGED where
       /\ pending' = [pending EXCEPT ![i] = Idle]

\* cloud-init has installed the agent and it has dialled in.
Boot(s) ==
    /\ srv[s] = "provisioning"
    /\ srv' = [srv EXCEPT ![s] = "active"]
    /\ UNCHANGED <<takes, where, pending>>

\* A person says which kinds of app a server takes, once it has called in, whatever runs on it and whatever has been
\* decided about it.
Label(s, kinds) ==
    /\ srv[s] \in {"active", "draining"}
    /\ takes' = [takes EXCEPT ![s] = kinds]
    /\ UNCHANGED <<srv, where, pending>>

Place(a, s) ==
    /\ where[a] = None
    /\ srv[s] = "active" /\ Takes(s, a)
    /\ where' = [where EXCEPT ![a] = s]
    /\ UNCHANGED <<srv, takes, pending>>

\* Move an app off a draining server: restore it from its snapshot on an active one.
Move(a, t) ==
    /\ where[a] # None
    /\ srv[where[a]] = "draining"
    /\ srv[t] = "active" /\ Takes(t, a)
    /\ where' = [where EXCEPT ![a] = t]
    /\ UNCHANGED <<srv, takes, pending>>

Next ==
    \/ \E i \in Scalers : Decide(i) \/ Apply(i)
    \/ \E s \in Servers : Boot(s) \/ \E kinds \in SUBSET Kinds : Label(s, kinds)
    \/ \E a \in Apps, s \in Servers : Place(a, s) \/ Move(a, s)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A i \in Scalers : WF_vars(Apply(i))
    /\ \A s \in Servers : WF_vars(Boot(s))
    /\ \A a \in Apps : WF_vars(\E s \in Servers : Place(a, s))

-----------------------------------------------------------------------------
TypeOK ==
    /\ srv \in [Servers -> {"absent", "provisioning", "active", "draining"}]
    /\ takes \in [Servers -> SUBSET Kinds]
    /\ where \in [Apps -> Servers \cup {None}]
    /\ pending \in [Scalers -> Decisions \cup {Idle}]

\* Never runs more servers than the account's max.
NeverOverMax == Size <= Max

\* Never destroys a server that still hosts an app: every placed app is on a server that exists.
AppsOnLiveServers == \A a \in Apps : where[a] # None => srv[where[a]] \in {"active", "draining"}

\* Scaling in never leaves the pool with nowhere to put an app.
AlwaysAnActiveServer == Active # {}

\* A scale-in and a scale-out never act on the same server at once: a server is destroyed only while it is
\* draining and empty, so an undrain or a placement that got to it first always wins.
DestroyOnlyEmptyDraining ==
    [][\A s \in Servers : (srv[s] # "absent" /\ srv'[s] = "absent") => (srv[s] = "draining" /\ ~Hosts(s))]_vars

\* Never does a move, a relief's or a drain's, land its app on a server that does not take its kind at that moment.
MovesLandWhereTaken ==
    [][\A a \in Apps : (where[a] # None /\ where'[a] # where[a]) => KindOf[a] \in takes[where'[a]]]_vars

\* Every app waiting for a server gets one, unless a person leaves no active server that takes its kind.
WaitingAppsArePlaced ==
    \A a \in Apps : where[a] = None ~> (where[a] # None \/ ~\E s \in Active : Takes(s, a))
=============================================================================
