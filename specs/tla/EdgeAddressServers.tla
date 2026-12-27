------------------------- MODULE EdgeAddressServers -------------------------
(***************************************************************************)
(* What the servers of EdgeAddress.tla do: the state that it and they      *)
(* share, and each step of a server, its agent and its router.             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Servers,
    Near,       \* the servers in the address's region
    Starts,     \* to begin with: the holder, the standby, and where the address is, None while its move to the holder runs
                \* (placement's order prefers some servers to others)
    Changes,    \* how many times servers may change or a provider's answer be lost: then they settle
    Mode,
    None

VARIABLES
    agent,      \* agent[s]: "calls", "quiet", or "long" once it has been quiet for the whole wait
    answers,    \* answers[s]: its router answers
    table,      \* table[s]: the table its router serves by: "none" fetched yet, "with" a part in the edge or "without"
    phase,      \* phase[s]: "active", "draining", "retired" (the control planes answer its agent no more) or "gone"
    budget,     \* changes still to come
    holder,     \* the record: the server the address should be routed to, or None
    standby,    \* the record: the server that takes it next, or None
    routes,     \* the record: the servers the provider may route the address to
    read,       \* the record: the server a pass last read the address at, or None
    provider,   \* where the provider routes the address, or None
    moving,     \* the server that a move the provider accepted is on its way to, or None
    pc,         \* pc[p]: "idle", "read" (it has read and chosen), "call" (it is to bring the provider to the record), "look"
                \* (it asks where the address is, with no lock) or "lock" (that look did not find it at the holder)
    seen,       \* seen[p]: the holder and the standby as plane p read them
    want,       \* want[p]: the holder and the standby it chose
    faults,     \* faults[p]: what must never happen, that its choice would do
    target,     \* target[p]: the holder plane p read, to look for the address at, or to route it to ("unlocked" only)
    again,      \* the `routes` and `read` a read after a yes is about to write while the record is as it was, or Unasked
    going,      \* servers whose destroy has checked and not yet acted ("unlocked" only)
    building,   \* servers whose table is being built, the record read and with no part for them ("edgefirst" only)
    wrong       \* what must never happen and did

serverVars == <<agent, answers, phase>>
recordVars == <<holder, standby>>
placeVars == <<routes, read>>
planeVars == <<pc, seen, want, faults, target, again>>
providerVars == <<provider, moving>>
vars == <<serverVars, table, budget, recordVars, placeVars, providerVars, planeVars, going, building, wrong>>

Nobody == <<None, None>>
Unasked == <<>>

Named(s) == s = holder \/ s = standby

\* Whether s may hold the address at all, whoever hears from it. "active" stands for all of it but the region: active,
\* labelled for production, made by Weft in the account, and able to add the address to itself where it must.
May(s) == phase[s] = "active" /\ (s \in Near \/ Mode = "anyregion")

-----------------------------------------------------------------------------
(* Servers *)

Changing == budget > 0 /\ budget' = budget - 1

\* Whether its agent is still answered. What becomes of the agent or router of one that is not changes nothing.
Kept(s) == phase[s] \in {"active", "draining"}

\* Its agent no longer reaches the control planes, or does again.
Agent(s) ==
    /\ Changing /\ Kept(s) /\ agent' = [agent EXCEPT ![s] = IF @ = "calls" THEN "quiet" ELSE "calls"]
    /\ UNCHANGED <<answers, phase, table, recordVars, placeVars, providerVars, planeVars, going, building, wrong>>

\* The wait after which a quiet holder may be replaced is over. Only a holder's is ever looked at.
WaitEnds(s) ==
    /\ agent[s] = "quiet" /\ s = holder /\ agent' = [agent EXCEPT ![s] = "long"]
    /\ UNCHANGED <<answers, phase, table, budget, recordVars, placeVars, providerVars, planeVars, going, building, wrong>>

Router(s) ==
    /\ Changing /\ Kept(s) /\ answers' = [answers EXCEPT ![s] = ~@]
    /\ UNCHANGED <<agent, phase, table, recordVars, placeVars, providerVars, planeVars, going, building, wrong>>

\* A person drains it, the autoscaler scales in, or it is labelled away from production.
Drain(s) ==
    /\ Changing /\ phase[s] = "active" /\ phase' = [phase EXCEPT ![s] = "draining"]
    /\ UNCHANGED <<agent, answers, table, recordVars, placeVars, providerVars, planeVars, going, building, wrong>>

\* Whether the record alone gives s a part in the edge.
Recorded(s) == Named(s) \/ (s \in routes /\ Mode # "dropped")

\* Its agent fetches a table and its router serves by it. A server that may not hold the address never may again, so
\* one read of the servers and then of the record tells what one read of both at the second's moment would.
Fetch(s) ==
    /\ agent[s] = "calls" /\ Kept(s) /\ Mode # "edgefirst"
    /\ LET part == IF Recorded(s) \/ (May(s) /\ Mode # "pair") THEN "with" ELSE "without" IN
        /\ table[s] # part
        /\ table' = [table EXCEPT ![s] = part]
    /\ UNCHANGED <<serverVars, budget, recordVars, placeVars, providerVars, planeVars, going, building, wrong>>

\* The other way round, as two steps: the record, then the servers.
ReadsRecord(s) ==
    /\ Mode = "edgefirst" /\ agent[s] = "calls" /\ Kept(s) /\ s \notin building
    /\ IF Recorded(s)
       THEN table[s] # "with" /\ table' = [table EXCEPT ![s] = "with"] /\ UNCHANGED building
       ELSE building' = building \cup {s} /\ UNCHANGED table
    /\ UNCHANGED <<serverVars, budget, recordVars, placeVars, providerVars, planeVars, going, wrong>>

ReadsServers(s) ==
    /\ s \in building
    /\ building' = building \ {s}
    /\ table' = [table EXCEPT ![s] = IF May(s) THEN "with" ELSE "without"]
    /\ UNCHANGED <<serverVars, budget, recordVars, placeVars, providerVars, planeVars, going, wrong>>

\* The machine is deleted, and what it was forgotten: an address routed to it is routed nowhere, and a move to it ends.
Gone(s) ==
    /\ phase' = [phase EXCEPT ![s] = "gone"]
    /\ agent' = [agent EXCEPT ![s] = "long"]
    /\ answers' = [answers EXCEPT ![s] = FALSE]
    /\ table' = [table EXCEPT ![s] = "none"]
    /\ routes' = routes \ {s} /\ UNCHANGED read
    /\ building' = building \ {s}
    /\ provider' = IF provider = s THEN None ELSE provider
    /\ moving' = IF moving = s THEN None ELSE moving
    /\ wrong' = IF provider = s /\ holder # None THEN wrong \cup {"lost"} ELSE wrong

\* The address is not routed to it and no move there may run, which where it is routed now does not say; or no server is
\* left to take it over from s, which then waits until no name leads there: EdgeGivenBack.tla.
Free(s) ==
    /\ ~Named(s)
    /\ (holder = None /\ Mode # "stuck") \/ (provider # s /\ (s \notin routes \/ Mode = "arriving"))

\* Under the edge lock: a drained server is retired, and from then on serves by the last table it fetched.
Retire(s) ==
    /\ Mode # "unlocked" /\ phase[s] = "draining" /\ (Free(s) \/ Mode = "retired")
    /\ phase' = [phase EXCEPT ![s] = "retired"] /\ building' = building \ {s}
    /\ wrong' = IF holder # None /\ s \in {provider, moving} THEN wrong \cup {"stale"} ELSE wrong
    /\ UNCHANGED <<agent, answers, table, budget, recordVars, placeVars, providerVars, planeVars, going>>

\* The same, for its machine. That may fail, and is asked for again.
Destroy(s) == phase[s] = "retired" /\ Free(s) /\ Gone(s) /\ UNCHANGED <<budget, recordVars, planeVars, going>>

\* Without it: the check, then the delete, as two steps.
DestroyChecks(s) ==
    /\ Mode = "unlocked" /\ phase[s] = "draining" /\ s \notin going /\ Free(s)
    /\ going' = going \cup {s}
    /\ UNCHANGED <<serverVars, table, budget, recordVars, placeVars, providerVars, planeVars, building, wrong>>

DestroyActs(s) ==
    /\ s \in going /\ going' = going \ {s} /\ Gone(s)
    /\ UNCHANGED <<budget, recordVars, planeVars>>

=============================================================================
