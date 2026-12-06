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
(* Naive = TRUE applies a decision as it was made, without the re-check.   *)
(* UncheckedRelieve = TRUE re-checks every decision but a relief, which    *)
(* moves its app wherever it was decided to go.                            *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS
    Servers,    \* server ids the provider may hand out
    Apps,       \* apps that need a server
    Scalers,    \* control-plane instances running the autoscaler
    Max,        \* the admin's limit: most servers in the account
    First,      \* the server the team starts with
    Naive,
    UncheckedRelieve

VARIABLES
    srv,        \* srv[s]: "absent", "provisioning", "active" or "draining"
    where,      \* where[a]: the server app a runs on, or None while it waits
    pending     \* pending[i]: the decision instance i has made and not yet applied

vars == <<srv, where, pending>>

None == "none"
Idle == [kind |-> "none", target |-> None, app |-> None, to |-> None]
Decisions ==
    {[kind |-> "out", target |-> None, app |-> None, to |-> None]}
    \cup [kind : {"drain", "undrain", "destroy"}, target : Servers, app : {None}, to : {None}]
    \cup [kind : {"relieve"}, target : Servers, app : Apps, to : Servers]

Size == Cardinality({s \in Servers : srv[s] # "absent"})
Active == {s \in Servers : srv[s] = "active"}
Hosts(s) == \E a \in Apps : where[a] = s

\* The policy's structural guards, and the apply-time re-check.
Valid(d) ==
    CASE d.kind = "out" -> Size < Max
      [] d.kind = "drain" -> srv[d.target] = "active" /\ Cardinality(Active) > 1
      [] d.kind = "undrain" -> srv[d.target] = "draining"
      [] d.kind = "destroy" -> srv[d.target] = "draining" /\ ~Hosts(d.target)
      [] d.kind = "relieve" ->
            /\ srv[d.target] = "active" /\ where[d.app] = d.target
            /\ srv[d.to] = "active" /\ d.to # d.target

Init ==
    /\ srv = [s \in Servers |-> IF s = First THEN "active" ELSE "absent"]
    /\ where = [a \in Apps |-> None]
    /\ pending = [i \in Scalers |-> Idle]

Decide(i) ==
    /\ pending[i] = Idle
    /\ \E d \in Decisions : Valid(d) /\ pending' = [pending EXCEPT ![i] = d]
    /\ UNCHANGED <<srv, where>>

Effect(d) ==
    CASE d.kind = "out" ->
            IF \E s \in Servers : srv[s] = "absent"
            THEN \E s \in Servers : srv[s] = "absent" /\ srv' = [srv EXCEPT ![s] = "provisioning"]
            ELSE UNCHANGED srv
      [] d.kind = "drain" -> srv' = [srv EXCEPT ![d.target] = "draining"]
      [] d.kind = "undrain" -> srv' = [srv EXCEPT ![d.target] = "active"]
      [] d.kind = "destroy" -> srv' = [srv EXCEPT ![d.target] = "absent"]

\* A relief moves its app (the store books the move only onto an active server, decision 0071); every other
\* decision changes the servers alone.
Apply(i) ==
    LET d == pending[i]
        checked == Naive \/ (UncheckedRelieve /\ d.kind = "relieve") \/ Valid(d)
    IN /\ d # Idle
       /\ IF d.kind = "relieve"
             THEN /\ IF checked /\ where[d.app] # None THEN where' = [where EXCEPT ![d.app] = d.to]
                                                     ELSE UNCHANGED where
                  /\ UNCHANGED srv
             ELSE /\ IF checked THEN Effect(d) ELSE UNCHANGED srv
                  /\ UNCHANGED where
       /\ pending' = [pending EXCEPT ![i] = Idle]

\* cloud-init has installed the agent and it has dialled in.
Boot(s) ==
    /\ srv[s] = "provisioning"
    /\ srv' = [srv EXCEPT ![s] = "active"]
    /\ UNCHANGED <<where, pending>>

Place(a, s) ==
    /\ where[a] = None
    /\ srv[s] = "active"
    /\ where' = [where EXCEPT ![a] = s]
    /\ UNCHANGED <<srv, pending>>

\* Move an app off a draining server: restore it from its snapshot on an active one.
Move(a, t) ==
    /\ where[a] # None
    /\ srv[where[a]] = "draining"
    /\ srv[t] = "active"
    /\ where' = [where EXCEPT ![a] = t]
    /\ UNCHANGED <<srv, pending>>

Next ==
    \/ \E i \in Scalers : Decide(i) \/ Apply(i)
    \/ \E s \in Servers : Boot(s)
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

\* Every app waiting for a server gets one.
WaitingAppsArePlaced == \A a \in Apps : where[a] = None ~> where[a] # None
=============================================================================
