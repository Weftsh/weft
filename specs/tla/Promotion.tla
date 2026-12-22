----------------------------- MODULE Promotion -----------------------------
(***************************************************************************)
(* Production pointed at a deployment whatever it was made as (decision    *)
(* 0036): a promote points it at one made as a preview, whose build is on  *)
(* the previews' server, while production is placed on another, moves to   *)
(* another (a drain, a failover), or was never placed at all               *)
(* (crates/application/src/{promoting,rebuilds}.rs, hostname::app_names).  *)
(*                                                                         *)
(* A server's routing table names the deployment production serves on      *)
(* production's own host wherever production is placed, and on every       *)
(* server while it is placed nowhere. A server without the build of what   *)
(* it is routed to asks to build it again, and the control plane judges    *)
(* whether the deployment runs there:                                      *)
(*                                                                         *)
(*   ByOwn = TRUE     by what it was deployed as alone, so a promoted      *)
(*                    preview is refused to production's server for ever;  *)
(*   Unplaced = TRUE  a promote places nothing, so a production that never *)
(*                    built is placed nowhere, and its jobs reach nobody.  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,
    MaxPromotes,  \* promotes and rollbacks, at most
    MaxMoves,     \* moves and failovers of production, at most
    ByOwn,
    Unplaced

VARIABLES
    live,      \* what production serves: "made-production", "made-preview", or None
    placed,    \* placed[a]: the server app a ("production", "previews") is placed on, or None
    built,     \* built[r]: the servers that have deployment r's build
    promotes, moves

vars == <<live, placed, built, promotes, moves>>

None == "none"
Deployments == {"made-production", "made-preview"}

\* What a deployment was made as, and every app it runs as while production serves `live`.
MadeAs(r) == IF r = "made-production" THEN "production" ELSE "previews"
RunsAs(r) == {MadeAs(r)} \cup (IF r = live THEN {"production"} ELSE {})

\* Whether server s's routing table names deployment r.
Routed(s, r) ==
    \/ r = live /\ placed["production"] \in {s, None}
    \/ placed[MadeAs(r)] = s

\* A preview is built where the previews are placed. Production built once too, or never.
Init ==
    \E previews \in Servers, production \in Servers \cup {None} :
        /\ placed = [production |-> production, previews |-> previews]
        /\ live = IF production = None THEN None ELSE "made-production"
        /\ built = [r \in Deployments |->
                       IF r = "made-preview" THEN {previews}
                       ELSE IF production = None THEN {} ELSE {production}]
        /\ promotes = 0
        /\ moves = 0

\* A promote, or a rollback, points production at the other deployment, and places production if it is placed
\* nowhere: on the server that has the build where it fits, else on another.
Promote(r) ==
    /\ promotes < MaxPromotes
    /\ r # live /\ built[r] # {}
    /\ live' = r
    /\ IF placed["production"] = None /\ ~Unplaced
       THEN \E s \in Servers : placed' = [placed EXCEPT !["production"] = s]
       ELSE UNCHANGED placed
    /\ promotes' = promotes + 1
    /\ UNCHANGED <<built, moves>>

\* Production goes to another server, which may lack the build.
Move ==
    /\ moves < MaxMoves
    /\ placed["production"] # None
    /\ \E s \in Servers \ {placed["production"]} : placed' = [placed EXCEPT !["production"] = s]
    /\ moves' = moves + 1
    /\ UNCHANGED <<live, built, promotes>>

\* A server asks for the build of what it is routed to and lacks, and is let build it.
Rebuild(s, r) ==
    /\ Routed(s, r) /\ s \notin built[r]
    /\ \E a \in (IF ByOwn THEN {MadeAs(r)} ELSE RunsAs(r)) : placed[a] = s
    /\ built' = [built EXCEPT ![r] = @ \cup {s}]
    /\ UNCHANGED <<live, placed, promotes, moves>>

\* Nothing left to do.
Rest ==
    /\ promotes = MaxPromotes /\ moves = MaxMoves
    /\ UNCHANGED vars

Next ==
    \/ \E r \in Deployments : Promote(r)
    \/ Move
    \/ \E s \in Servers, r \in Deployments : Rebuild(s, r)
    \/ Rest

Spec == Init /\ [][Next]_vars /\ \A s \in Servers, r \in Deployments : WF_vars(Rebuild(s, r))

-----------------------------------------------------------------------------
TypeOK ==
    /\ live \in Deployments \cup {None}
    /\ placed \in [{"production", "previews"} -> Servers \cup {None}]
    /\ built \in [Deployments -> SUBSET Servers]
    /\ promotes \in 0..MaxPromotes
    /\ moves \in 0..MaxMoves

\* What production serves is placed: one server runs it, and its background jobs have a server to go to.
LiveIsPlaced == live # None => placed["production"] # None

\* A server builds a deployment again only where an app that deployment runs as is placed.
BuiltWhereItRuns ==
    [][\A s \in Servers, r \in Deployments :
          (s \in built'[r] /\ s \notin built[r]) => \E a \in RunsAs(r) : placed[a] = s]_vars

\* The server production is placed on comes to have the build of what production serves.
ProductionServes ==
    <>[](live # None /\ placed["production"] # None => placed["production"] \in built[live])
=============================================================================
