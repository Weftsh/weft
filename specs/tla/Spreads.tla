------------------------------ MODULE Spreads ------------------------------
(***************************************************************************)
(* A production spread across a team's servers (decision 0178;            *)
(* crates/application/src/spreading.rs, SpreadStore, the router's         *)
(* `spread` module).                                                       *)
(*                                                                         *)
(* One app's home is A: it builds there and its crons and jobs run there.  *)
(* Each control plane reads the store, chooses to spread the app to a     *)
(* server or to end a spread, and asks the store to make it so. A spread   *)
(* starts (its server's agent takes the build and starts the app, and      *)
(* nothing else knows it), serves once its agent says the app runs there   *)
(* (names point at it, and the routers of the app's other servers may send *)
(* to it), leaves (names and routers stop sending to it, but it runs and   *)
(* serves what still reaches it) and is gone once nothing can send to it.  *)
(* A server may start draining, which ends its spreads; any one server may *)
(* die, after which the failover drops the spreads on it and, if it was    *)
(* the home, makes a serving spread the home or else places the app anew;  *)
(* a deploy leaves every spread without the new revision until its agent   *)
(* starts it. Each server's router and agent act on the table they last    *)
(* read, which may be stale; a resolver keeps the names it last read. A    *)
(* request reaches a server the resolver names: a router whose own app is  *)
(* up serves it, or sends it on to another server its table says serves    *)
(* the app (none up here, or more in flight than it takes), once at most;  *)
(* one sent on waits there until the app is up.                            *)
(*                                                                         *)
(* Mode "correct". "unchecked": the store spreads to the server the plane  *)
(* chose without checking it again (it may have become the home, or be    *)
(* draining). "abrupt": a serving spread is gone at once, with no leaving. *)
(* "early": a leaving spread is gone while a name or a router may still    *)
(* send to it. "keep": a drain leaves the server's spreads serving.        *)
(* "kept": a failover makes a spread's server the home and keeps the       *)
(* spread. "again": a router sends on a request another router sent it.    *)
(* "uncertified": a spread serves as soon as its app runs, whatever         *)
(* certificates its server lacks.                                          *)
(*                                                                         *)
(* `certs` holds the servers that say they have the app's certificates; a  *)
(* certificate a server has got and not said yet counts as not got. The    *)
(* authority gives one when it likes, or never. A server can get its own   *)
(* while its spread only starts and no name leads there: the authority     *)
(* asks at the home, whose router passes the question on to it, and it     *)
(* answers. A server whose router does not say that it can (one from       *)
(* before it could) is not modelled, nor is a name that DNS leads to       *)
(* neither server: the code holds no spread up for either, but for the two *)
(* minutes it gives a name with no address, as its lookup may have failed. *)
(* Left out too: a home that gets a certificate only once the spread       *)
(* serves. Its server asks for that one then, as for a custom domain added *)
(* later.                                                                  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Requests,
    Changes,    \* how many spreads, ends, drains, deaths and deploys may happen: then things settle
    Mode

Servers == {"A", "B", "C"}
Phases == {"none", "starting", "serving", "leaving"}

\* Every step of a spread's phase: crates/domain/src/spreads.rs's TRANSITIONS, held equal by a test. A spread is
\* made starting, serves, and ends: at once while starting, by leaving while serving. "drop" is the failover's, for a
\* spread on a dead server; "promote" is the failover's too, for the serving spread it makes the home.
\* BEGIN TRANSITIONS
Transitions == {
    <<"none", "spread", "starting">>,
    <<"starting", "serve", "serving">>,
    <<"starting", "end", "none">>,
    <<"serving", "end", "leaving">>,
    <<"leaving", "gone", "none">>,
    <<"starting", "drop", "none">>,
    <<"serving", "drop", "none">>,
    <<"leaving", "drop", "none">>,
    <<"serving", "promote", "none">>
}
\* END TRANSITIONS
States == {"idle", "waiting", "answered", "refused", "lost"}

VARIABLES
    home,       \* the server the app is placed on
    spread,     \* spread[s]: the app's spread on s, by phase
    draining,   \* the servers that stand draining and take no new app
    dead,       \* the servers whose machine has stopped (at most one)
    table,      \* table[s]: what s's router and agent last read: whether s runs the app, and the others serving it
    up,         \* up[s]: the app's current revision is up on s
    dns,        \* the servers the resolver last read the app's names as pointing at
    req,        \* req[r]: where request r is, how often it was sent on, and how it ended
    pc,         \* pc[p]: "idle", or "chosen" once plane p has read and chosen
    want,       \* want[p]: what plane p chose
    budget,     \* changes still to come
    deployed,   \* a deploy has happened
    certs       \* the servers that say they have the app's certificates

vars == <<home, spread, draining, dead, table, up, dns, req, pc, want, budget, deployed, certs>>

Runs(s) == s = home \/ spread[s] \in {"starting", "serving", "leaving"}
Serving == {home} \cup {s \in Servers : spread[s] = "serving"}
\* What a server's table says now: whether it runs the app, and the others serving it whose agents are calling.
Current(s) == [runs |-> Runs(s), others |-> (Serving \ {s}) \ dead]
\* What the app's names point at: the servers serving it whose agents are calling, or the home while there are none.
Published == IF Serving \ dead = {} THEN {home} ELSE Serving \ dead
Waiting(s) == {r \in Requests : req[r].state = "waiting" /\ req[r].at = s}

TypeOK ==
    /\ home \in Servers
    /\ spread \in [Servers -> Phases]
    /\ draining \subseteq Servers
    /\ dead \subseteq Servers
    /\ table \in [Servers -> [runs : BOOLEAN, others : SUBSET Servers]]
    /\ up \in [Servers -> BOOLEAN]
    /\ dns \subseteq Servers
    /\ req \in [Requests -> [at : Servers, hops : 0..2, state : States, gone : BOOLEAN]]
    /\ pc \in [Planes -> {"idle", "chosen"}]
    /\ want \in [Planes -> [op : {"spread", "end"}, s : Servers]]
    /\ budget \in 0..Changes
    /\ deployed \in BOOLEAN
    /\ certs \subseteq Servers

Init ==
    /\ home = "A"
    /\ spread = [s \in Servers |-> "none"]
    /\ draining = {}
    /\ dead = {}
    /\ table = [s \in Servers |-> [runs |-> s = "A", others |-> {}]]
    /\ up = [s \in Servers |-> s = "A"]
    /\ dns = {"A"}
    /\ req = [r \in Requests |-> [at |-> "A", hops |-> 0, state |-> "idle", gone |-> FALSE]]
    /\ pc = [p \in Planes |-> "idle"]
    /\ want = [p \in Planes |-> [op |-> "spread", s |-> "B"]]
    /\ budget = Changes
    /\ deployed = FALSE
    /\ certs = {"A"}

\* Whether the store may spread the app to s now.
Spreadable(s) == spread[s] = "none" /\ s # home /\ s \notin draining /\ s \notin dead

\* A plane reads the store and chooses: spread to a server that takes the app, or end a spread starting or serving.
Decide(p) ==
    /\ pc[p] = "idle"
    /\ budget > 0
    /\ \E s \in Servers :
        \/ Spreadable(s) /\ want' = [want EXCEPT ![p] = [op |-> "spread", s |-> s]]
        \/ spread[s] \in {"starting", "serving"} /\ want' = [want EXCEPT ![p] = [op |-> "end", s |-> s]]
    /\ pc' = [pc EXCEPT ![p] = "chosen"]
    /\ UNCHANGED <<home, spread, draining, dead, table, up, dns, req, budget, deployed, certs>>

\* The store applies the plane's choice, judged as it holds things now.
Apply(p) ==
    /\ pc[p] = "chosen"
    /\ budget > 0
    /\ LET s == want[p].s IN
        IF want[p].op = "spread"
        THEN spread' = IF Mode = "unchecked" \/ Spreadable(s)
                       THEN [spread EXCEPT ![s] = "starting"] ELSE spread
        ELSE spread' = CASE spread[s] = "starting" -> [spread EXCEPT ![s] = "none"]
                         [] spread[s] = "serving" ->
                                [spread EXCEPT ![s] = IF Mode = "abrupt" THEN "none" ELSE "leaving"]
                         [] OTHER -> spread
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ budget' = budget - 1
    /\ UNCHANGED <<home, draining, dead, table, up, dns, req, want, deployed, certs>>

\* The authority gives a server a certificate for the app its table says it runs. Taken only where it can matter, to
\* keep the states few: at a server whose spread starts, and at the home while one does.
Certify(s) ==
    /\ s \notin dead \cup certs
    /\ table[s].runs
    /\ spread[s] = "starting" \/ (s = home /\ \E t \in Servers : spread[t] = "starting")
    /\ certs' = certs \cup {s}
    /\ UNCHANGED <<home, spread, draining, dead, table, up, dns, req, pc, want, budget, deployed>>

\* Whether s lacks a certificate that the home, while its agent is calling, has.
Lacks(s) == home \in certs \ dead /\ s \notin certs

\* The agent of a starting spread says the app runs there and its server lacks no certificate: the store makes it
\* serving.
Serve(s) ==
    /\ spread[s] = "starting"
    /\ s \notin dead
    /\ table[s].runs /\ up[s]
    /\ Mode = "uncertified" \/ ~Lacks(s)
    /\ spread' = [spread EXCEPT ![s] = "serving"]
    /\ UNCHANGED <<home, draining, dead, table, up, dns, req, pc, want, budget, deployed, certs>>

\* A leaving spread is gone once no name, no router's table and no waiting request can reach it any more.
Gone(s) ==
    /\ spread[s] = "leaving"
    /\ Mode = "early" \/ (/\ s \notin dns
                         /\ \A t \in Servers \ dead : s \notin table[t].others
                         /\ Waiting(s) = {})
    /\ spread' = [spread EXCEPT ![s] = "none"]
    /\ UNCHANGED <<home, draining, dead, table, up, dns, req, pc, want, budget, deployed, certs>>

\* A server starts draining: in the same transaction its spreads end, a starting one at once, a serving one leaving.
Drain(s) ==
    /\ budget > 0
    /\ s \notin draining
    /\ draining' = draining \cup {s}
    /\ spread' = IF Mode = "keep" THEN spread
                 ELSE [spread EXCEPT ![s] = CASE spread[s] = "starting" -> "none"
                                              [] spread[s] = "serving" -> "leaving"
                                              [] OTHER -> spread[s]]
    /\ budget' = budget - 1
    /\ UNCHANGED <<home, dead, table, up, dns, req, pc, want, deployed, certs>>

\* A server's machine stops: its app is down, and what waits there is lost.
Die(s) ==
    /\ budget > 0
    /\ dead = {}
    /\ dead' = {s}
    /\ up' = [up EXCEPT ![s] = FALSE]
    /\ budget' = budget - 1
    /\ UNCHANGED <<home, spread, draining, table, dns, req, pc, want, deployed, certs>>

\* The failover moves a dead home: to a serving spread's server where there is one, ending that spread in the same
\* compare-and-set, or else to any server that takes apps.
FailOver ==
    /\ home \in dead
    /\ LET serving == {t \in Servers \ (dead \cup draining) : spread[t] = "serving"}
           others == Servers \ (dead \cup draining)
       IN \E t \in (IF serving # {} THEN serving ELSE others) :
            /\ home' = t
            /\ spread' = IF Mode = "kept" THEN spread ELSE [spread EXCEPT ![t] = "none"]
    /\ UNCHANGED <<draining, dead, table, up, dns, req, pc, want, budget, deployed, certs>>

\* The failover drops a dead server's spread: it answers nothing, so it leaves nothing.
DropDead(s) ==
    /\ s \in dead
    /\ spread[s] # "none"
    /\ spread' = [spread EXCEPT ![s] = "none"]
    /\ UNCHANGED <<home, draining, dead, table, up, dns, req, pc, want, budget, deployed, certs>>

\* A new revision goes live: each spread is without it until its agent starts it; the home's replicas roll.
Deploy ==
    /\ budget > 0
    /\ ~deployed
    /\ up' = [s \in Servers |-> IF s = home THEN up[s] ELSE FALSE]
    /\ deployed' = TRUE
    /\ budget' = budget - 1
    /\ UNCHANGED <<home, spread, draining, dead, table, dns, req, pc, want, certs>>

Read(s) ==
    /\ s \notin dead
    /\ table[s] # Current(s)
    /\ table' = [table EXCEPT ![s] = Current(s)]
    /\ UNCHANGED <<home, spread, draining, dead, up, dns, req, pc, want, budget, deployed, certs>>

Start(s) ==
    /\ s \notin dead
    /\ table[s].runs /\ ~up[s]
    /\ up' = [up EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<home, spread, draining, dead, table, dns, req, pc, want, budget, deployed, certs>>

Stop(s) ==
    /\ s \notin dead
    /\ ~table[s].runs /\ up[s]
    /\ Waiting(s) = {}
    /\ up' = [up EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<home, spread, draining, dead, table, dns, req, pc, want, budget, deployed, certs>>

Resolve ==
    /\ dns # Published
    /\ dns' = Published
    /\ UNCHANGED <<home, spread, draining, dead, table, up, req, pc, want, budget, deployed, certs>>

Arrive(r) ==
    /\ req[r].state = "idle"
    /\ \E s \in dns : req' = [req EXCEPT ![r] = [at |-> s, hops |-> 0, state |-> "waiting", gone |-> FALSE]]
    /\ UNCHANGED <<home, spread, draining, dead, table, up, dns, pc, want, budget, deployed, certs>>

Lose(r) ==
    /\ req[r].state = "waiting"
    /\ req[r].at \in dead
    /\ req' = [req EXCEPT ![r].state = "lost"]
    /\ UNCHANGED <<home, spread, draining, dead, table, up, dns, pc, want, budget, deployed, certs>>

\* The router where request r waits: serves it, sends it on, or refuses it when its table has no such app.
Handle(r) ==
    LET s == req[r].at IN
    /\ req[r].state = "waiting"
    /\ s \notin dead
    /\ \/ table[s].runs /\ up[s] /\ req' = [req EXCEPT ![r].state = "answered"]
       \/ /\ table[s].runs
          /\ req[r].hops = 0 \/ (Mode = "again" /\ req[r].hops = 1)
          /\ \E t \in table[s].others : req' = [req EXCEPT ![r].at = t, ![r].hops = req[r].hops + 1]
       \/ ~table[s].runs /\ req' = [req EXCEPT ![r].state = "refused", ![r].gone = ~Runs(s)]
    /\ UNCHANGED <<home, spread, draining, dead, table, up, dns, pc, want, budget, deployed, certs>>

Next ==
    \/ \E p \in Planes : Decide(p) \/ Apply(p)
    \/ \E s \in Servers : Serve(s) \/ Gone(s) \/ Drain(s) \/ Die(s) \/ DropDead(s) \/ Read(s) \/ Start(s) \/ Stop(s)
                            \/ Certify(s)
    \/ FailOver \/ Deploy \/ Resolve
    \/ \E r \in Requests : Arrive(r) \/ Lose(r) \/ Handle(r)

\* Certify has none: the authority may never answer.
Fairness ==
    /\ \A s \in Servers : WF_vars(Serve(s)) /\ WF_vars(Gone(s)) /\ WF_vars(DropDead(s)) /\ WF_vars(Read(s))
                         /\ WF_vars(Start(s)) /\ WF_vars(Stop(s))
    /\ WF_vars(FailOver) /\ WF_vars(Resolve)
    /\ \A r \in Requests : WF_vars(Lose(r)) /\ WF_vars(Handle(r))
    /\ \A p \in Planes : WF_vars(Apply(p))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must never happen.                                                 *)
(***************************************************************************)
\* The home never holds a spread of its own app: one server would run it twice, and its crons from both.
HomeNeverSpread == spread[home] = "none"
\* A draining server takes no new app, and serves none for long: its spreads are leaving or gone.
NoSpreadWhileDraining == \A s \in draining : spread[s] \in {"none", "leaving"}
\* A request is sent on at most once, so two routers never pass it back and forth.
NeverSentTwice == \A r \in Requests : req[r].hops <= 1
\* No request is refused by a server whose spread has gone: names, tables and waits all let go of it first.
NeverRefusedAfterGone == \A r \in Requests : ~(req[r].state = "refused" /\ req[r].gone)

\* No spread begins to serve while its server lacks a certificate that its home, when that is calling, has.
ServesCertified ==
    [][\A s \in Servers : spread[s] = "starting" /\ spread'[s] = "serving" => ~Lacks(s)]_vars

(***************************************************************************)
(* What must happen.                                                       *)
(***************************************************************************)
\* Every request that reaches a server ends: answered there or where it was sent, or lost with a server that died.
EveryRequestEnds == \A r \in Requests : req[r].state = "waiting" ~> req[r].state \in {"answered", "refused", "lost"}
\* A spread's phase changes only by the table.
StepsInTable ==
    [][\A s \in Servers : spread'[s] # spread[s] => \E t \in Transitions : t[1] = spread[s] /\ t[3] = spread'[s]]_vars
\* In the end no spread starts still whose server has the certificates and runs the app: it serves, or was ended.
CertifiedServes == <>[](\A s \in Servers : ~(spread[s] = "starting" /\ s \in certs /\ up[s]))
\* In the end the app runs where the store says and nowhere else.
SettlesWhereStored == <>[](\A s \in Servers \ dead : up[s] <=> Runs(s))

=============================================================================
