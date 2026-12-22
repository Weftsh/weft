----------------------------- MODULE Promotion -----------------------------
(***************************************************************************)
(* Production pointed at a deployment whatever it was made as (decision    *)
(* 0036): a promote points it at one made as a preview, whose build is on  *)
(* the previews' server, or at one whose build production's server has     *)
(* since removed, while production is placed on another server, moves to   *)
(* another (a drain, a failover), or was never placed at all               *)
(* (crates/application/src/{promoting,rebuilds}.rs, hostname::app_names,   *)
(* bins/agent/src/standing_in.rs).                                         *)
(*                                                                         *)
(* A server's routing table names the deployment production serves on      *)
(* production's own host wherever production is placed, and on every       *)
(* server while it is placed nowhere. A server without the build of what   *)
(* it is routed to asks to build it again, and the control plane judges    *)
(* whether the deployment runs there. Each server reads the newest table   *)
(* in a step of its own (Refresh), and until it has the build of what the  *)
(* table names, the deployment production served there before goes on      *)
(* being served in its place, by the newest table's rules (who may see it, *)
(* the firewall, the domains, whether it is served at all).                *)
(*                                                                         *)
(*   ByOwn = TRUE     judges by what it was deployed as alone, so a        *)
(*                    promoted preview is refused to production's server   *)
(*                    for ever;                                            *)
(*   Unplaced = TRUE  a promote places nothing, so a production that never *)
(*                    built is placed nowhere, and its jobs reach nobody;  *)
(*   AtOnce = TRUE    a server serves what the newest table names, built   *)
(*                    there or not: production answers 503 meanwhile;      *)
(*   OldRules = TRUE  a server waiting for a build keeps the table before  *)
(*                    whole, its rules with it;                            *)
(*   Workers = TRUE   a build starts its workers as it ends, while those   *)
(*                    of the deployment served meanwhile still run;        *)
(*   Early = TRUE     a server calls the crons of what the newest table    *)
(*                    names once its build is there, while it still serves *)
(*                    the deployment before;                               *)
(*   Unstarted = TRUE a build is one once it is written, before its        *)
(*                    processes answered: an agent that stops in between   *)
(*                    leaves one that the next takes for good.             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,
    MaxPromotes,  \* promotes and rollbacks, at most
    MaxMoves,     \* moves and failovers of production, at most
    MaxRules,     \* changes to the project's rules, at most
    ByOwn,
    Unplaced,
    AtOnce,
    OldRules,
    Workers,
    Early,
    Unstarted

VARIABLES
    live,      \* what production serves: "made-production", "made-preview", or None
    placed,    \* placed[a]: the server app a ("production", "previews") is placed on, or None
    ready,     \* the deployments that built once, which a promote may name
    built,     \* built[r]: the servers that have deployment r's build
    rules,     \* the version of the project's rules
    serves,    \* serves[s]: the deployment s serves on production's host, or None
    by,        \* by[s]: the version of the rules s serves it by, 0 where it serves nothing
    read,      \* read[s]: the version in the newest table s read, 0 where it serves nothing
    working,   \* working[s]: the deployments whose workers s runs as production's
    cut,       \* the builds taken for good whose processes never answered, by server and deployment
    promotes, moves

control == <<live, placed, ready, rules, promotes, moves>>
server == <<serves, by, read, working, cut>>
vars == <<control, built, server>>

None == "none"
Deployments == {"made-production", "made-preview"}

\* What a deployment was made as, and every app it runs as while production serves `live`.
MadeAs(r) == IF r = "made-production" THEN "production" ELSE "previews"
RunsAs(r) == {MadeAs(r)} \cup (IF r = live THEN {"production"} ELSE {})

\* Whether server s's newest routing table names production's host, and whether it names deployment r at all.
ServesHere(s) == live # None /\ placed["production"] \in {s, None}
Routed(s, r) ==
    \/ r = live /\ ServesHere(s)
    \/ r \in ready /\ placed[MadeAs(r)] = s

\* A preview is built where the previews are placed. Production built once too, or never.
Init ==
    \E previews \in Servers, production \in Servers \cup {None} :
        /\ placed = [production |-> production, previews |-> previews]
        /\ live = IF production = None THEN None ELSE "made-production"
        /\ ready = IF production = None THEN {"made-preview"} ELSE Deployments
        /\ built = [r \in Deployments |->
                       IF r = "made-preview" THEN {previews}
                       ELSE IF production = None THEN {} ELSE {production}]
        /\ serves = [s \in Servers |-> IF s = production THEN "made-production" ELSE None]
        /\ working = [s \in Servers |-> IF s = production THEN {"made-production"} ELSE {}]
        /\ cut = {}
        /\ rules = 0
        /\ by = [s \in Servers |-> 0]
        /\ read = [s \in Servers |-> 0]
        /\ promotes = 0
        /\ moves = 0

\* A promote, or a rollback, points production at the other deployment, and places production if it is placed
\* nowhere: on the server that has the build where it fits, else on another.
Promote(r) ==
    /\ promotes < MaxPromotes
    /\ r # live /\ r \in ready
    /\ live' = r
    /\ IF placed["production"] = None /\ ~Unplaced
       THEN \E s \in Servers : placed' = [placed EXCEPT !["production"] = s]
       ELSE UNCHANGED placed
    /\ promotes' = promotes + 1
    /\ UNCHANGED <<ready, rules, moves, built, server>>

\* Production goes to another server, which may lack the build.
Move ==
    /\ moves < MaxMoves
    /\ placed["production"] # None
    /\ \E s \in Servers \ {placed["production"]} : placed' = [placed EXCEPT !["production"] = s]
    /\ moves' = moves + 1
    /\ UNCHANGED <<live, ready, rules, promotes, built, server>>

\* The project is made private, taken down, or its firewall or domains change.
ChangeRules ==
    /\ rules < MaxRules
    /\ rules' = rules + 1
    /\ UNCHANGED <<live, placed, ready, promotes, moves, built, server>>

\* What s serves on production's host by the newest table: what the table names once its build is here, else the
\* deployment it serves there now, whose build it has, else what the table names, answered 503 until it is built.
Standing(s) ==
    CASE ~ServesHere(s) -> None
      [] ServesHere(s) /\ (AtOnce \/ s \in built[live]) -> live
      [] OTHER -> IF serves[s] # None /\ s \in built[serves[s]] THEN serves[s] ELSE live

\* s reads the newest table, and runs the workers of what it serves, those it no longer serves stopped first.
Refresh(s) ==
    LET now == Standing(s)
        waits == now # None /\ now # live
    IN /\ serves' = [serves EXCEPT ![s] = now]
       /\ read' = [read EXCEPT ![s] = IF now = None THEN 0 ELSE rules]
       /\ by' = [by EXCEPT ![s] = IF now = None THEN 0 ELSE IF OldRules /\ waits THEN @ ELSE rules]
       /\ working' = [working EXCEPT ![s] = IF now # None /\ s \in built[now] THEN {now} ELSE {}]
       /\ UNCHANGED <<control, built, cut>>
       /\ server' # server

\* While s works on a job, which may take minutes, it starts and stops nothing: it reads the newest table for its
\* rules alone, for what it serves (rules_alone).
ReadRules(s) ==
    /\ serves[s] # None /\ ServesHere(s)
    /\ read' = [read EXCEPT ![s] = rules]
    /\ by' = [by EXCEPT ![s] = rules]
    /\ UNCHANGED <<control, built, serves, working, cut>>
    /\ server' # server

\* A server asks for the build of what it is routed to and lacks, and is let build it. One that fails changes
\* nothing, and is asked for again. What production is to serve starts its web processes alone as it is built, and is
\* a build once they answered.
Asked(s, r) ==
    /\ Routed(s, r) /\ s \notin built[r]
    /\ \E a \in (IF ByOwn THEN {MadeAs(r)} ELSE RunsAs(r)) : placed[a] = s

Rebuild(s, r) ==
    /\ Asked(s, r)
    /\ built' = [built EXCEPT ![r] = @ \cup {s}]
    /\ working' = IF Workers /\ r = live /\ ServesHere(s)
                  THEN [working EXCEPT ![s] = @ \cup {r}] ELSE working
    /\ UNCHANGED <<control, serves, by, read, cut>>

\* The agent stops before the processes of what it built answered. The next asks for the build again, which changes
\* nothing here, unless it takes what it finds for one.
Stop(s, r) ==
    /\ Unstarted /\ Asked(s, r)
    /\ built' = [built EXCEPT ![r] = @ \cup {s}]
    /\ cut' = cut \cup {<<s, r>>}
    /\ UNCHANGED <<control, serves, by, read, working>>

\* A server short of disk removes a build that no table routes and it does not serve.
Remove(s, r) ==
    /\ s \in built[r] /\ ~Routed(s, r) /\ serves[s] # r
    /\ built' = [built EXCEPT ![r] = @ \ {s}]
    /\ UNCHANGED <<control, server>>

\* Nothing left to do.
Rest ==
    /\ promotes = MaxPromotes \/ Cardinality(ready) = 1
    /\ moves = MaxMoves /\ rules = MaxRules
    /\ UNCHANGED vars

Next ==
    \/ \E r \in Deployments : Promote(r)
    \/ Move
    \/ ChangeRules
    \/ \E s \in Servers : Refresh(s) \/ ReadRules(s)
    \/ \E s \in Servers, r \in Deployments : Rebuild(s, r) \/ Stop(s, r) \/ Remove(s, r)
    \/ Rest

Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A s \in Servers : WF_vars(Refresh(s))
    /\ \A s \in Servers, r \in Deployments : WF_vars(Rebuild(s, r))

-----------------------------------------------------------------------------
TypeOK ==
    /\ live \in Deployments \cup {None}
    /\ placed \in [{"production", "previews"} -> Servers \cup {None}]
    /\ ready \in SUBSET Deployments
    /\ built \in [Deployments -> SUBSET Servers]
    /\ rules \in 0..MaxRules
    /\ serves \in [Servers -> Deployments \cup {None}]
    /\ by \in [Servers -> 0..MaxRules]
    /\ read \in [Servers -> 0..MaxRules]
    /\ working \in [Servers -> SUBSET Deployments]
    /\ cut \in SUBSET (Servers \X Deployments)
    /\ promotes \in 0..MaxPromotes
    /\ moves \in 0..MaxMoves

\* What production serves is placed: one server runs it, and its background jobs have a server to go to.
LiveIsPlaced == live # None => placed["production"] # None

\* A server never serves production by rules older than those of the newest table it read.
NewestRules == \A s \in Servers : by[s] = read[s]

\* Two deployments' workers never run at once as production's on a server.
OneDeploymentWorks == \A s \in Servers : Cardinality(working[s]) <= 1

\* The deployment whose crons s calls: a cron is due at any moment, also between two of its reads of the table.
CronsOf(s) == IF Early \/ s \notin built[serves[s]] THEN Standing(s) ELSE serves[s]

\* A server calls the crons of the deployment it serves production with, and of no other.
CronsOfWhatIsServed ==
    \A s \in Servers :
        (ServesHere(s) /\ serves[s] # None /\ s \in built[serves[s]]) => CronsOf(s) = serves[s]

\* A server that serves production never comes to answer that it is not ready while it goes on being production's:
\* what it served before is still built there, and what it comes to serve answered.
NeverTurnedAway ==
    [][\A s \in Servers :
          (/\ serves[s] # None /\ s \in built[serves[s]]
           /\ serves'[s] # None) => s \in built'[serves'[s]] /\ <<s, serves'[s]>> \notin cut']_vars

\* A server builds a deployment again only where an app that deployment runs as is placed.
BuiltWhereItRuns ==
    [][\A s \in Servers, r \in Deployments :
          (s \in built'[r] /\ s \notin built[r]) => \E a \in RunsAs(r) : placed[a] = s]_vars

\* The server production is placed on comes to have the build of what production serves, and to serve it.
ProductionServes ==
    <>[](live # None /\ placed["production"] # None =>
            /\ placed["production"] \in built[live]
            /\ serves[placed["production"]] = live)
=============================================================================
