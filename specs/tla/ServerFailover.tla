--------------------------- MODULE ServerFailover ---------------------------
(***************************************************************************)
(* A failed server's apps started again on the team's other servers        *)
(* (decision 0177; crates/application/src/failover.rs, ServerStore's       *)
(* fail_over).                                                             *)
(*                                                                         *)
(* One server, A, holds both apps; B and C have room for one each. A's     *)
(* agent dies or is cut off and comes back, its router stops answering and *)
(* answers again, and every control plane may be down for a while (an      *)
(* outage, after which every agent has been quiet). Agents that can call   *)
(* do, each call refreshing what the store holds of them and which apps    *)
(* they believe are theirs. An agent fires an app's crons only from a      *)
(* routing table it fetched from a control plane in that same check, so    *)
(* one that cannot reach a control plane fires none. A control plane reads *)
(* where apps are, which servers are quiet and whether A's router answered *)
(* its probe, chooses an app on a quiet server whose router did not answer *)
(* and a target that is not quiet with room as it read it, and asks the    *)
(* store to fail it over. After an outage a control plane fails nothing    *)
(* over until a minute has passed, in which every agent that can call has  *)
(* called.                                                                 *)
(*                                                                         *)
(* An app takes one place on any server here. How much it takes may differ *)
(* from server to server (decision 0257): the store counts the figure it   *)
(* writes with the new server.                                             *)
(*                                                                         *)
(* Mode "correct": the store fails the app over only if it is still on the *)
(* server it leaves, that server is quiet and the target is not, as the    *)
(* store holds them then, and the target has room for it then; an agent    *)
(* fires crons from a table it fetched in that check. "stale": the store   *)
(* judges who is quiet by the control plane's read. "unlocked": the store  *)
(* does not check the app is still where the plane read it. "roomless":    *)
(* the store does not count the target's room again. "lasttable": an agent *)
(* that cannot reach a control plane fires crons from the last table it    *)
(* fetched. "nograce": a control plane fails over as soon as it is back.   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS
    Planes,
    Apps,
    Changes,    \* how many times A, its router and the control planes may change: then they settle
    Mode

Servers == {"A", "B", "C"}
Room == [s \in Servers |-> IF s = "A" THEN 2 ELSE 1]

VARIABLES
    alive,      \* alive[s]: s's agent runs and reaches the control planes when they are up
    routerUp,   \* routerUp: A's router answers a probe from outside
    cpUp,       \* the control planes are up
    budget,     \* changes still to come
    fresh,      \* fresh[s]: the store holds a call from s's agent within the wait before it counts as failed
    believes,   \* believes[s]: the apps s's agent was last told are its own
    outaged,    \* outaged[s]: s lost its freshness only while the control planes were down, and has not called since
    place,      \* place[a]: the server app a is placed on
    log,        \* the activity log's failovers: <<app, from, to>>, oldest first
    grace,      \* grace[p]: plane p is back from an outage and waits its minute
    pc,         \* pc[p]: "idle", or "chosen" once it has read and chosen
    want,       \* want[p]: what plane p chose: [app, from, to]
    seenFresh,  \* seenFresh[p]: who plane p read as not quiet
    wrong,      \* a failover was made off a server whose agent the store held as calling
    hasty       \* a failover was made off a server quiet only because the control planes were down

vars == <<alive, routerUp, cpUp, budget, fresh, believes, outaged, place, log, grace, pc, want,
          seenFresh, wrong, hasty>>

Placed(s) == {a \in Apps : place[a] = s}
Used(s) == Cardinality(Placed(s))
CanCall(s) == alive[s] /\ cpUp

Init ==
    /\ alive = [s \in Servers |-> TRUE]
    /\ routerUp = TRUE
    /\ cpUp = TRUE
    /\ budget = Changes
    /\ fresh = [s \in Servers |-> TRUE]
    /\ believes = [s \in Servers |-> IF s = "A" THEN Apps ELSE {}]
    /\ outaged = [s \in Servers |-> FALSE]
    /\ place = [a \in Apps |-> "A"]
    /\ log = <<>>
    /\ grace = [p \in Planes |-> FALSE]
    /\ pc = [p \in Planes |-> "idle"]
    /\ want = [p \in Planes |-> [app |-> CHOOSE a \in Apps : TRUE, from |-> "A", to |-> "B"]]
    /\ seenFresh = [p \in Planes |-> Servers]
    /\ wrong = FALSE
    /\ hasty = FALSE

-----------------------------------------------------------------------------
\* The world changing: A's agent dies or comes back, A's router stops or answers, the control planes go down or come
\* back (with every plane waiting its minute, but in "nograce").
Change ==
    /\ budget > 0
    /\ budget' = budget - 1
    /\ \/ /\ alive' = [alive EXCEPT !["A"] = ~@]
          /\ outaged' = [outaged EXCEPT !["A"] = FALSE]
          /\ UNCHANGED <<routerUp, cpUp, grace, pc>>
       \/ /\ routerUp' = ~routerUp
          /\ UNCHANGED <<alive, cpUp, outaged, grace, pc>>
       \/ /\ cpUp
          /\ cpUp' = FALSE
          /\ pc' = [p \in Planes |-> "idle"]
          /\ UNCHANGED <<alive, routerUp, outaged, grace>>
       \/ /\ ~cpUp
          /\ cpUp' = TRUE
          /\ grace' = [p \in Planes |-> Mode /= "nograce"]
          /\ UNCHANGED <<alive, routerUp, outaged, pc>>
    /\ UNCHANGED <<fresh, believes, place, log, want, seenFresh, wrong, hasty>>

\* An agent's call: the store holds it, and it is told which apps are its own.
Call(s) ==
    /\ CanCall(s)
    /\ ~(fresh[s] /\ believes[s] = Placed(s))
    /\ fresh' = [fresh EXCEPT ![s] = TRUE]
    /\ believes' = [believes EXCEPT ![s] = Placed(s)]
    /\ outaged' = [outaged EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<alive, routerUp, cpUp, budget, place, log, grace, pc, want, seenFresh, wrong, hasty>>

\* The wait before a server counts as failed passes with no call from its agent.
GoesQuiet(s) ==
    /\ ~CanCall(s)
    /\ fresh[s]
    /\ fresh' = [fresh EXCEPT ![s] = FALSE]
    /\ outaged' = [outaged EXCEPT ![s] = alive[s]]
    /\ UNCHANGED <<alive, routerUp, cpUp, budget, believes, place, log, grace, pc, want, seenFresh,
                   wrong, hasty>>

\* A plane's minute after an outage passes: every agent that can call has called by then.
GraceEnds(p) ==
    /\ cpUp
    /\ grace[p]
    /\ \A s \in Servers : alive[s] => fresh[s]
    /\ grace' = [grace EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<alive, routerUp, cpUp, budget, fresh, believes, outaged, place, log, pc, want,
                   seenFresh, wrong, hasty>>

-----------------------------------------------------------------------------
\* A plane reads the placements, who is quiet and whether A's router answers, and chooses an app to fail over and a
\* target for it from what it read.
Choose(p) ==
    /\ cpUp
    /\ ~grace[p]
    /\ pc[p] = "idle"
    /\ \E a \in Apps, t \in Servers :
        LET f == place[a] IN
        /\ ~fresh[f]
        /\ (f = "A" => ~routerUp)
        /\ t /= f
        /\ fresh[t]
        /\ Used(t) < Room[t]
        /\ want' = [want EXCEPT ![p] = [app |-> a, from |-> f, to |-> t]]
    /\ seenFresh' = [seenFresh EXCEPT ![p] = {s \in Servers : fresh[s]}]
    /\ pc' = [pc EXCEPT ![p] = "chosen"]
    /\ UNCHANGED <<alive, routerUp, cpUp, budget, fresh, believes, outaged, place, log, grace, wrong, hasty>>

\* Whether the store makes the failover plane p asks for.
Makes(p) ==
    LET w == want[p]
        still == place[w.app] = w.from
        quiet == IF Mode = "stale" THEN w.from \notin seenFresh[p] /\ w.to \in seenFresh[p]
                 ELSE ~fresh[w.from] /\ fresh[w.to]
        room == Used(w.to) < Room[w.to]
    IN CASE Mode = "unlocked" -> quiet /\ room /\ place[w.app] /= w.to
         [] Mode = "roomless" -> still /\ quiet
         [] OTHER -> still /\ quiet /\ room

FailOver(p) ==
    /\ cpUp
    /\ pc[p] = "chosen"
    /\ LET w == want[p] IN
       IF Makes(p)
          THEN /\ wrong' = (wrong \/ fresh[place[w.app]])
               /\ hasty' = (hasty \/ outaged[place[w.app]])
               /\ place' = [place EXCEPT ![w.app] = w.to]
               /\ log' = Append(log, <<w.app, place[w.app], w.to>>)
          ELSE UNCHANGED <<place, log, wrong, hasty>>
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<alive, routerUp, cpUp, budget, fresh, believes, outaged, grace, want, seenFresh>>

Next ==
    \/ Change
    \/ \E s \in Servers : Call(s) \/ GoesQuiet(s)
    \/ \E p \in Planes : GraceEnds(p) \/ Choose(p) \/ FailOver(p)

Fairness ==
    /\ \A s \in Servers : WF_vars(Call(s)) /\ WF_vars(GoesQuiet(s))
    /\ \A p \in Planes : WF_vars(GraceEnds(p)) /\ WF_vars(Choose(p)) /\ WF_vars(FailOver(p))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
TypeOK ==
    /\ alive \in [Servers -> BOOLEAN]
    /\ fresh \in [Servers -> BOOLEAN]
    /\ believes \in [Servers -> SUBSET Apps]
    /\ place \in [Apps -> Servers]
    /\ pc \in [Planes -> {"idle", "chosen"}]

\* No server ever holds more apps than it has room for.
NeverRoomExceeded == \A s \in Servers : Used(s) <= Room[s]

\* No app is failed over off a server whose agent the store holds as calling.
NeverWhileCalling == ~wrong

\* No app is failed over off a server that was quiet only because the control planes were down.
NeverAfterAnOutage == ~hasty

\* Each failover is of an app from the server it was on, and is told once: an app is moved off A once at most.
OnceEach ==
    /\ \A i \in 1..Len(log) : log[i][2] /= log[i][3]
    /\ \A a \in Apps : Cardinality({i \in 1..Len(log) : log[i][1] = a /\ log[i][2] = "A"}) <= 1

\* At most one server fires an app's crons at any moment. An agent that can call fires from the table it fetches in
\* the same check, which says where apps are placed then. One that cannot call is cut off or not running: in
\* "lasttable" it fires from the last table it fetched (one not running fires nothing either way, but the model does not
\* tell the two apart, so it counts the worse).
Fires(s, a) == IF CanCall(s) THEN place[a] = s ELSE Mode = "lasttable" /\ a \in believes[s]
NoDoubleCron == \A a \in Apps : Cardinality({s \in Servers : Fires(s, a)}) <= 1

\* Once A stays dead, its router silent and the control planes up, every app is in the end off A.
OffAInTheEnd == (<>[](~alive["A"] /\ ~routerUp /\ cpUp)) => <>(\A a \in Apps : place[a] /= "A")
=============================================================================
