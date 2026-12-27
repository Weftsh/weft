----------------------------- MODULE EdgeAddress -----------------------------
(***************************************************************************)
(* A team's edge address (decision 0086): the provider's floating address  *)
(* on one of the team's servers, the holder, to which the provider routes  *)
(* it; which server it may move to, the standby first; and what that       *)
(* server's router was told by then.                                       *)
(*                                                                         *)
(* A server's agent is cut off from the control planes and comes back, its *)
(* router stops and answers again, and it starts draining and once drained *)
(* is retired, its agent answered no more, and then destroyed. Its router  *)
(* serves by the last routing table its agent fetched. With a part in the  *)
(* edge in it, it passes on the apps that run elsewhere; without one it    *)
(* refuses them. A table has that part while the server may hold the       *)
(* address (active, and in its region: Near), and while the record names   *)
(* it or says the provider may route the address to it.                    *)
(*                                                                         *)
(* Control planes each take passes: read the record and the servers, ask   *)
(* the quiet ones' routers, choose the holder and the standby (Chosen),    *)
(* and write the record by compare-and-set; then bring the provider to the *)
(* record. The provider says yes to a move before it has made it, takes no *)
(* other until that one is over, and may fail to make it; its answer may   *)
(* be lost, and the plane may stop before it asks. So the record says      *)
(* first that the address may be routed to the new server too, and goes on *)
(* saying so of each until a pass has read the address at the holder. It   *)
(* also says at which server a pass last read the address, and at none     *)
(* from when a move is about to be asked for. After a yes a plane reads    *)
(* the address again without the lock, asking for nothing, and writes what *)
(* it found by compare-and-set. A pass that reads a record whose address   *)
(* rests at its holder asks the provider first with no lock, writes        *)
(* nothing, and goes on under the lock only where the address is not       *)
(* there. A server is retired and destroyed only once the record neither   *)
(* names it nor, while another is to take the address, says so of it.      *)
(*                                                                         *)
(* Mode "correct": the write is judged against the servers as they stand   *)
(* (a server that started draining is never written in), and the provider  *)
(* call and the destroy are each taken under the team's edge lock, so each *)
(* reads and acts as one step. The naive versions, which EdgeAddress.md    *)
(* tells apart: "unchecked": the write is judged against the servers as    *)
(* the plane read them. "unlocked": the provider call and the destroy each *)
(* read, then act. "sticky": a pass keeps the holder it read. "anyregion": *)
(* a pass chooses servers the provider will not route the address to.      *)
(* "stuck": the destroy waits for the address to be routed elsewhere where *)
(* no server is left to take it. "pair": only the holder and the standby   *)
(* have a part. "dropped": the old holder loses its part as the record     *)
(* changes. "unasked": a quiet agent is a failed server. "untold": a pass  *)
(* does not look at who has its part. "forever": a quiet holder that       *)
(* answers keeps the address. "named": with no agent calling, only the     *)
(* holder and the standby are asked. "heard": the record says where the    *)
(* address may be only once the provider answered. "accepted": the         *)
(* provider's yes is taken for the move. "two": the record forgets where   *)
(* the address was asked for before. "edgefirst": a table is built from    *)
(* the edge's record first, and the servers after it. "retired": a drained *)
(* server is retired without a look at the edge. "arriving": with a look   *)
(* only at where the address is. "yes": the provider's yes to a move is    *)
(* written as a read. "started": turning on writes the holder as read.     *)
(* "older": asking for a move leaves the older read. "late": what a read   *)
(* after a yes found is written whatever the record says by then.          *)
(* "glanced": the address being at the holder is enough for the look with  *)
(* no lock, whatever else the record says.                                 *)
(*                                                                         *)
(* The rules are decision 0086's of 22 December 2026. The tests of         *)
(* weft_domain::edge and routing_edge_tests.rs hold the code to be neither *)
(* "pair" nor "edgefirst", edge_moves_tests.rs none of "dropped", "heard", *)
(* "accepted", "two", "yes", "started" and "older", nor                    *)
(* edge_read_again_tests.rs "late", nor edge_resting_tests.rs "glanced",   *)
(* those of weft_domain::edge_chosen, edge_quiet_tests.rs and              *)
(* edge_told_tests.rs none of "unasked", "forever", "named" and "untold".  *)
(***************************************************************************)
EXTENDS EdgeAddressServers

\* Edge mode was just turned on, or a server just joined: any but the holder may have fetched no table yet.
Init ==
    /\ agent = [s \in Servers |-> "calls"] /\ answers = [s \in Servers |-> TRUE]
    /\ phase = [s \in Servers |-> "active"] /\ budget = Changes
    /\ \E start \in Starts, new \in SUBSET Servers :
        /\ holder = start[1] /\ standby = start[2] /\ provider = start[3] /\ routes = {holder}
        /\ moving = IF provider = None THEN holder ELSE None
        /\ read = IF Mode = "started" THEN holder ELSE provider
        /\ holder \notin new
        /\ table = [s \in Servers |-> IF s \in new THEN "none"
                                      ELSE IF s \in Near /\ (Mode # "pair" \/ Named(s)) THEN "with"
                                      ELSE "without"]
    /\ pc = [p \in Planes |-> "idle"]
    /\ seen = [p \in Planes |-> Nobody] /\ want = [p \in Planes |-> Nobody]
    /\ faults = [p \in Planes |-> {}] /\ target = [p \in Planes |-> None] /\ again = Unasked
    /\ going = {} /\ building = {} /\ wrong = {}

-----------------------------------------------------------------------------
(* What a pass chooses *)

\* Those that may hold the address and whose router answers, and of them those whose agent calls.
Answering == {s \in Servers : May(s) /\ answers[s]}
Eligible == {s \in Answering : agent[s] = "calls"}

\* Those that can take the address: the eligible ones, and with no agent calling, those whose router answers.
Able ==
    IF Eligible # {} \/ Mode = "unasked" THEN Eligible
    ELSE IF Mode = "named" THEN {s \in Answering : Named(s)}
    ELSE Answering

Told(among) == {s \in among : table[s] = "with"}

\* The first of `among` in a fixed order (placement's order: most free memory first).
First(among) == IF among = {} THEN None ELSE CHOOSE s \in among : TRUE

\* The one of `among` to take the address next: those with their part first, and of either the standby first.
Taker(among) ==
    LET best == IF Told(among) # {} /\ Mode # "untold" THEN Told(among) ELSE among
    IN IF standby \in best THEN standby ELSE First(best)

\* Whether the holder keeps the address: while it is eligible; while only its agent is quiet, until the wait is over
\* and a server that can take it has its part. With no agent calling, a holder that has its part itself stays.
Keeps ==
    \/ holder \in Eligible
    \/ /\ holder \in Answering /\ Mode # "unasked"
       /\ \/ agent[holder] = "quiet"
          \/ Mode = "forever"
          \/ Told(Able \ {holder}) = {}
          \/ Eligible = {} /\ table[holder] = "with"
    \/ Mode = "sticky" /\ holder # None

\* The standby is one whose agent calls, or none: with no agent calling, every one that may hold the address is asked.
Chosen ==
    LET h == IF Keeps THEN holder ELSE Taker(Able)
        b == IF standby \in Eligible \ {h} THEN standby ELSE Taker(Eligible \ {h})
    IN <<h, b>>

\* What must never happen, that moving the address to h would do, by what the pass read and was answered.
Faults(h) ==
    IF h = holder THEN {}
    ELSE (IF h # None /\ table[h] # "with" /\ Told(IF Eligible # {} THEN Eligible ELSE Answering) # {}
          THEN {"untold"} ELSE {})
         \cup (IF holder \in Answering /\ agent[holder] # "long" THEN {"early"} ELSE {})

-----------------------------------------------------------------------------
(* Control planes *)

\* It reads the record and the servers, asks the routers and chooses. With nothing to change it goes on to the provider.
Read(p) ==
    /\ pc[p] = "idle"
    /\ LET c == Chosen IN
        IF c = <<holder, standby>>
        THEN /\ pc' = [pc EXCEPT ![p] = "call"]
             /\ target' = [target EXCEPT ![p] = IF Mode = "unlocked" THEN holder ELSE None]
             /\ UNCHANGED <<seen, want, faults>>
        ELSE /\ pc' = [pc EXCEPT ![p] = "read"]
             /\ seen' = [seen EXCEPT ![p] = <<holder, standby>>]
             /\ want' = [want EXCEPT ![p] = c]
             /\ faults' = [faults EXCEPT ![p] = Faults(c[1])]
             /\ UNCHANGED target
    /\ UNCHANGED <<serverVars, table, budget, recordVars, placeVars, providerVars, again, going, building, wrong>>

\* Each server a write names must be active as the servers stand; as the plane read them, each was.
Writable(s) == s = None \/ Mode = "unchecked" \/ phase[s] = "active"

\* The compare-and-set: written only when the record is as the plane read it. A holder that has left the pool meanwhile
\* is not taken from early. A record that changed is not the one that a read after a yes began with (`again`).
Decide(p) ==
    /\ pc[p] = "read"
    /\ LET c == want[p] IN
        IF <<holder, standby>> = seen[p] /\ Writable(c[1]) /\ Writable(c[2])
        THEN /\ holder' = c[1] /\ standby' = c[2]
             /\ wrong' = wrong \cup (IF holder # None /\ ~May(holder) THEN faults[p] \ {"early"} ELSE faults[p])
        ELSE UNCHANGED <<recordVars, wrong>>
    /\ pc' = [pc EXCEPT ![p] = "call"]
    /\ seen' = [seen EXCEPT ![p] = Nobody]
    /\ want' = [want EXCEPT ![p] = Nobody]
    /\ faults' = [faults EXCEPT ![p] = {}]
    /\ target' = [target EXCEPT ![p] = IF Mode = "unlocked" THEN holder' ELSE None]
    /\ again' = IF Mode = "late" \/ recordVars' = recordVars THEN again ELSE Unasked
    /\ UNCHANGED <<serverVars, table, budget, placeVars, providerVars, going, building>>

Called(p) == IF Mode = "unlocked" THEN target[p] ELSE holder

\* Whether the provider accepts a move to `to`: a machine it still has, in the address's region, while no other move runs.
Accepts(to) == moving = None /\ phase[to] # "gone" /\ to \in Near

\* What the record says before the provider is asked to move the address to `to`: where a read just showed it, where it
\* is about to be asked for, and where it was asked for before, as such a move may still run.
Before(to) == ((IF Mode = "two" THEN {} ELSE routes) \cup {provider, to}) \ {None}

\* And where it says the address was read, which it then no longer is.
Unread == IF Mode = "older" THEN read ELSE None

\* The first step of a look with no lock: the record is read, and the address rests at its holder (EdgeRecord::rests_at).
\* `target` is the holder it read, which may be old by the time the provider answers.
Glance(p) ==
    /\ pc[p] = "call" /\ holder # None /\ (Mode = "glanced" \/ (read = holder /\ routes = {holder}))
    /\ pc' = [pc EXCEPT ![p] = "look"] /\ target' = [target EXCEPT ![p] = holder]
    /\ UNCHANGED <<serverVars, table, budget, recordVars, placeVars, providerVars, seen, want, faults, again>>
    /\ UNCHANGED <<going, building, wrong>>

\* The other step: the provider says where the address is. At that holder the pass is over, with nothing written;
\* anywhere else it goes on under the lock, and reads the record again there.
Glanced(p) ==
    /\ pc[p] = "look"
    /\ LET there == provider = target[p] IN
        /\ pc' = [pc EXCEPT ![p] = IF there THEN "idle" ELSE "lock"]
        /\ target' = [target EXCEPT ![p] = IF ~there /\ Mode = "unlocked" THEN @ ELSE None]
    /\ UNCHANGED <<serverVars, table, budget, recordVars, placeVars, providerVars, seen, want, faults, again>>
    /\ UNCHANGED <<going, building, wrong>>

\* A pass may go under the lock without that look too: it read the record before the address came to rest, or could not
\* open the account's token.
CallOver(p) ==
    /\ pc[p] \in {"call", "lock"}
    /\ pc' = [pc EXCEPT ![p] = "idle"] /\ target' = [target EXCEPT ![p] = None]
    /\ again' = IF Mode = "late" \/ placeVars' = placeVars THEN again ELSE Unasked
    /\ UNCHANGED <<serverVars, table, recordVars, provider, seen, want, faults, going, building, wrong>>

\* Under the edge lock: read the holder and where the address is, and ask for a move where the two differ. The provider's
\* yes is not the move, which ends later or fails: only a read of the address at the holder drops the others from the
\* record. That a move to another server is over by such a read is taken for granted: a move takes a provider seconds, and
\* the holder must have changed back meanwhile. With no holder the provider is not asked.
Reconcile(p) ==
    /\ LET to == Called(p) IN
        IF to = None THEN UNCHANGED <<placeVars, moving>>
        ELSE IF provider = to THEN moving = None /\ routes' = {to} /\ read' = to /\ UNCHANGED moving
        ELSE /\ moving' = IF Accepts(to) THEN to ELSE moving
             /\ routes' = IF Mode = "accepted" /\ Accepts(to) THEN {to} ELSE Before(to)
             /\ read' = IF Mode = "yes" /\ Accepts(to) THEN to ELSE Unread
    /\ CallOver(p) /\ UNCHANGED budget

\* The same, and the plane stops once the record says it, or the provider's answer is lost, whether it accepted or not.
Unheard(p) ==
    /\ Changing /\ Called(p) \notin {None, provider}
    /\ moving' \in {moving, IF Accepts(Called(p)) THEN Called(p) ELSE moving}
    /\ routes' = IF Mode = "heard" THEN routes ELSE Before(Called(p))
    /\ read' = IF Mode = "heard" THEN read ELSE Unread
    /\ CallOver(p)

\* A plane that heard a yes asks again soon after, before the next pass, where the address is, and for no move. It holds
\* no lock, as the provider may take long to answer: one step reads the record and the address. That no move runs which
\* would take the address from the holder is taken for granted as above.
Found == IF provider = holder THEN <<{holder}, holder>> ELSE <<Before(holder), Unread>>

ReadAgain ==
    /\ holder # None /\ again = Unasked
    /\ provider = holder => moving = None
    /\ Found # placeVars   \* Else it writes nothing, now or later.
    /\ again' = Found
    /\ UNCHANGED <<serverVars, table, budget, recordVars, placeVars, providerVars, pc, seen, want, faults, target>>
    /\ UNCHANGED <<going, building, wrong>>

\* The other step writes what it found, by compare-and-set: after any other write of the record there is nothing to write,
\* as the record is never again what it was (`NoWayBack`).
KeepAgain ==
    /\ again # Unasked /\ again' = Unasked
    /\ routes' = {s \in again[1] : phase[s] # "gone"} /\ read' = again[2]
    /\ UNCHANGED <<serverVars, table, budget, recordVars, providerVars, pc, seen, want, faults, target>>
    /\ UNCHANGED <<going, building, wrong>>

\* The provider has moved the address, or gives the move up.
MoveOver ==
    /\ moving # None /\ moving' = None
    /\ UNCHANGED <<serverVars, table, recordVars, placeVars, planeVars, going, building, wrong>>
MoveEnds == MoveOver /\ provider' = moving /\ UNCHANGED budget
MoveFails == MoveOver /\ Changing /\ UNCHANGED provider

-----------------------------------------------------------------------------
\* What the servers do by themselves, and a pass over the edge.
Settling(s) == WaitEnds(s) \/ Fetch(s) \/ Retire(s) \/ Destroy(s)
Pass(p) == Read(p) \/ Decide(p) \/ Glance(p) \/ Glanced(p) \/ Reconcile(p)

Next ==
    \/ \E s \in Servers :
        \/ Settling(s)
        \/ Agent(s) \/ Router(s) \/ Drain(s)
        \/ ReadsRecord(s) \/ ReadsServers(s) \/ DestroyChecks(s) \/ DestroyActs(s)
    \/ \E p \in Planes : Pass(p) \/ Unheard(p)
    \/ ReadAgain \/ KeepAgain \/ MoveEnds \/ MoveFails

\* Only that some server and some plane go on: a plane may stop for good halfway through a pass.
Fairness ==
    /\ WF_vars(\E p \in Planes : Pass(p))
    /\ WF_vars(\E s \in Servers : Settling(s))
    /\ WF_vars(MoveEnds)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
TypeOK ==
    /\ agent \in [Servers -> {"calls", "quiet", "long"}] /\ answers \in [Servers -> BOOLEAN]
    /\ table \in [Servers -> {"none", "with", "without"}]
    /\ phase \in [Servers -> {"active", "draining", "retired", "gone"}]
    /\ holder \in Servers \cup {None} /\ standby \in Servers \cup {None}
    /\ provider \in Servers \cup {None} /\ moving \in Servers \cup {None}
    /\ budget \in 0..Changes /\ routes \subseteq Servers /\ read \in Servers \cup {None}
    /\ pc \in [Planes -> {"idle", "read", "call", "look", "lock"}]
    /\ going \subseteq Servers /\ building \subseteq Servers /\ wrong \subseteq {"lost", "stale", "untold", "early"}

TwoServers == holder = None \/ holder # standby

\* The record never names a server that has been destroyed.
NamesNoGone == /\ holder = None \/ phase[holder] # "gone"
               /\ standby = None \/ phase[standby] # "gone"

\* No server is destroyed with the address routed to it while another is to take it: the address moves first.
MovedFirst == "lost" \notin wrong

\* No server stops being told where the apps run while the address is routed to it or on its way there.
ToldToTheEnd == "stale" \notin wrong

\* The address is never moved to a server without its part in the edge while another that has one could take it.
ToldFirst == "untold" \notin wrong

\* Before the wait is over, the address is never taken from a holder whose router answered when the pass asked it and
\* which has not left the pool.
QuietKeeps == "early" \notin wrong

\* A server the provider routes the address to never fetches a table that takes its part away.
RoutedKeepsPart ==
    [][\A s \in Servers :
        provider = s /\ phase'[s] # "gone" /\ table[s] = "with" => table'[s] = "with"]_vars

\* Once things settle, the address is routed to a server that answers and has its part, while one that may has a table.
Converges == <>[]((\E s \in Answering : table[s] # "none") => provider \in Told(Answering))

\* A holder whose agent never calls again loses the address to a server that calls, while there is one.
CallingTakes == <>[](Eligible # {} => provider \in Eligible)

\* Once things settle, the record says the address may be routed to the holder alone: no other is believed for ever.
ForgetsOthers == <>[](holder # None => routes = {holder})

\* The record never says that the address was read at its holder while the provider has it elsewhere.
RestsWhereRead == holder # None /\ read = holder => provider = holder

\* While holder and standby stay, and with them the revision, the record only ever says more servers, but for those gone,
\* until it says that the address was read at the holder, and then stays: it never matches an older one by chance.
NoWayBack ==
    [][holder # None /\ recordVars' = recordVars /\ placeVars' # placeVars =>
        /\ read # holder
        /\ \/ read' = holder
           \/ read' \in {read, None} /\ \A s \in routes : s \in routes' \/ phase'[s] = "gone"]_vars

\* Once things settle, the record says that it was.
Rests == <>[](holder # None => read = holder)

\* A server on its way out is destroyed in the end, the last one too: until then it is billed.
DrainedGoes == \A s \in Servers : phase[s] = "draining" ~> phase[s] = "gone"

=============================================================================
