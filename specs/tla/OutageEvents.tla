---------------------------- MODULE OutageEvents ----------------------------
(***************************************************************************)
(* The event `server.offline`, queued once for each webhook that listens   *)
(* (decision 0236; `servers_offline` in bins/control-plane/src/hooks.rs,   *)
(* `emit_missing` in crates/application/src/webhooks_deliver.rs, and       *)
(* `missing` and `enqueue` of both webhook stores).                        *)
(*                                                                         *)
(* Servers go offline, each outage an event with one name. Every control   *)
(* plane looks again and again, with no lock between them. A look reads in *)
(* one statement which events the webhook listens for and does not have,   *)
(* and then queues those one at a time. Each is judged again as the        *)
(* webhook's row is held: one it has by now is not queued, and neither is  *)
(* one for which there is no room. Between any two of these steps others   *)
(* do theirs, a delivery ends, a person turns the webhook on or off, or    *)
(* the store fails or the control plane stops, and the look is over.       *)
(*                                                                         *)
(* Variant "trusting" queues what the read found, without asking again.    *)
(* Variant "roomy" asks again for the event alone, and not for the room.   *)
(* Variant "waiting" takes an event for missing once its delivery ended.   *)
(* Variant "deaf" reads for a webhook that does not listen, too.           *)
(* Variant "once" has an outage asked about by the first look alone.       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,     \* control planes on one store
    Outages,    \* the outages there may be, each with its event
    Most,       \* how many deliveries may wait for the webhook
    MaxFaults,  \* how often a look ends on the way, in all
    Variant     \* "safe", "trusting", "roomy", "waiting", "deaf" or "once"

VARIABLES
    listens,    \* whether the webhook is on and asked for the event
    raised,     \* the outages that have begun
    row,        \* row[o]: the delivery of o's event: "none", "waits" or "ended"
    phase,      \* phase[p]: "idle", or "queues" once p's look has read
    found,      \* found[p]: what p read as missing and has not come to yet
    asked,      \* the outages a look has asked about ("once" alone)
    faults,     \* how often a look ended on the way
    queued,     \* queued[o]: how many times o's event was queued: history
    heard       \* the outages the webhook listened during, at some moment: history

vars == <<listens, raised, row, phase, found, asked, faults, queued, heard>>

Waiting == {o \in Outages : row[o] = "waits"}

TypeOK ==
    /\ listens \in BOOLEAN
    /\ raised \subseteq Outages
    /\ row \in [Outages -> {"none", "waits", "ended"}]
    /\ phase \in [Planes -> {"idle", "queues"}]
    /\ found \in [Planes -> SUBSET Outages]
    /\ asked \subseteq Outages
    /\ faults \in 0..MaxFaults
    /\ queued \in [Outages -> Nat]
    /\ heard \subseteq Outages

Init ==
    /\ listens \in BOOLEAN
    /\ raised = {}
    /\ row = [o \in Outages |-> "none"]
    /\ phase = [p \in Planes |-> "idle"]
    /\ found = [p \in Planes |-> {}]
    /\ asked = {}
    /\ faults = 0
    /\ queued = [o \in Outages |-> 0]
    /\ heard = {}

Begin(o) ==
    /\ o \notin raised
    /\ raised' = raised \cup {o}
    /\ heard' = IF listens THEN heard \cup {o} ELSE heard
    /\ UNCHANGED <<listens, row, phase, found, asked, faults, queued>>

\* A person turns the webhook on or off.
Turn ==
    /\ listens' = ~listens
    /\ heard' = IF listens' THEN heard \cup raised ELSE heard
    /\ UNCHANGED <<raised, row, phase, found, asked, faults, queued>>

\* The delivery ends, sent or given up.
End(o) ==
    /\ row[o] = "waits"
    /\ row' = [row EXCEPT ![o] = "ended"]
    /\ UNCHANGED <<listens, raised, phase, found, asked, faults, queued, heard>>

Missing(o) == IF Variant = "waiting" THEN row[o] /= "waits" ELSE row[o] = "none"

Read(p) ==
    /\ phase[p] = "idle"
    /\ LET about == IF Variant = "once" THEN raised \ asked ELSE raised
       IN found' = [found EXCEPT ![p] = {o \in about : Missing(o) /\ (listens \/ Variant = "deaf")}]
    /\ asked' = IF Variant = "once" THEN raised ELSE asked
    /\ phase' = [phase EXCEPT ![p] = "queues"]
    /\ UNCHANGED <<listens, raised, row, faults, queued, heard>>

Taken(o) ==
    /\ Variant = "trusting" \/ Missing(o)
    /\ Variant \in {"trusting", "roomy"} \/ Cardinality(Waiting) < Most

\* One of those it found, in one transaction that holds the webhook's row.
Queue(p, o) ==
    /\ o \in found[p]
    /\ found' = [found EXCEPT ![p] = @ \ {o}]
    /\ IF Taken(o)
          THEN /\ row' = [row EXCEPT ![o] = "waits"]
               /\ queued' = [queued EXCEPT ![o] = @ + 1]
          ELSE UNCHANGED <<row, queued>>
    /\ UNCHANGED <<listens, raised, phase, asked, faults, heard>>

Done(p) ==
    /\ phase[p] = "queues"
    /\ found[p] = {}
    /\ phase' = [phase EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<listens, raised, row, found, asked, faults, queued, heard>>

\* The store fails, or the control plane stops: what is left of the look is forgotten.
Fail(p) ==
    /\ phase[p] = "queues"
    /\ faults < MaxFaults
    /\ faults' = faults + 1
    /\ found' = [found EXCEPT ![p] = {}]
    /\ phase' = [phase EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<listens, raised, row, asked, queued, heard>>

Next ==
    \/ Turn
    \/ \E o \in Outages : Begin(o) \/ End(o)
    \/ \E p \in Planes : Read(p) \/ Done(p) \/ Fail(p) \/ \E o \in Outages : Queue(p, o)

\* The control planes keep looking and what waits is sent or given up. Outages and people are left free.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A o \in Outages : WF_vars(End(o))
    /\ \A p \in Planes :
        WF_vars(Read(p)) /\ WF_vars(Done(p)) /\ \A o \in Outages : WF_vars(Queue(p, o))

-----------------------------------------------------------------------------
\* However many look, and whatever became of its delivery, an event is queued once.
QueuedOnce == \A o \in Outages : queued[o] <= 1

\* No more wait for a webhook than may.
WithinMost == Cardinality(Waiting) <= Most

\* A webhook that never listened during an outage is not told of it.
OnlyWhoListens == \A o \in Outages : queued[o] > 0 => o \in heard

\* An outage is queued in the end for a webhook that goes on listening, whatever was lost on the way.
QueuedInTheEnd == \A o \in Outages : (o \in raised /\ <>[]listens) ~> queued[o] > 0
=============================================================================
