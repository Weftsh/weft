--------------------------- MODULE BackgroundJobs ---------------------------
(***************************************************************************)
(* One background job (decision 0057, crates/domain/src/background_job.rs) *)
(* delivered to its app by agents, under leases, until the app answers     *)
(* 2xx or its attempts run out.                                            *)
(*                                                                         *)
(* A job waits until it is due, an agent claims it for a lease and POSTs   *)
(* it to the app, and reports the answer. A failure, or a lease that runs  *)
(* out with no report, puts the job back to wait out a backoff; the last   *)
(* attempt's failure makes it dead. Agents crash, lose the network and     *)
(* come back with a report long after; the app may be slow enough that a   *)
(* second delivery starts while the first is still running (deliveries    *)
(* are at least once). Time is ticks left on the lease or the backoff.     *)
(*                                                                         *)
(* A server reads its routing table apart from its claims, so it may be    *)
(* handed a job before its table routes the app, as just after a start     *)
(* (decision 1829) or once a takedown is lifted. The delivery then waits   *)
(* for the table, for WaitTicks at most (bins/agent/src/deliveries.rs).    *)
(*                                                                         *)
(* Naive picks a broken control plane, for the must-fail configs:          *)
(*   "stale"   accepts a report from any delivery still under way, not     *)
(*             only the attempt the store holds;                           *)
(*   "endless" retries without a limit;                                    *)
(*   "early"   hands a job out before its backoff has passed;              *)
(* or a broken agent:                                                      *)
(*   "unrouted" sends a delivery at once, whatever its table routes;       *)
(*   "patient"  waits for its table for as long as that takes.             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,        \* agents that may claim it (production moves between servers)
    MaxAttempts,
    LeaseTicks,
    BackoffTicks,
    WaitTicks,      \* how long a delivery waits for its server's table
    MaxStops,       \* how often the team stops the app
    Naive           \* "none", or one of the broken ones above

VARIABLES
    state,      \* "waiting", "delivering", "done" or "dead"
    due,        \* ticks until a waiting job may be claimed
    left,       \* ticks left on the lease
    holder,     \* the server holding the lease, or None
    attempts,
    inflight,   \* deliveries under way at agents: <<server, attempt>>
    sent,       \* those of them sent to the router; the others wait for the table
    routed,     \* servers whose routing table, as last read, routes the app
    running,    \* whether the app is to run: live, not stopped by its team, nor taken down
    stops,      \* how often it was stopped
    cut,        \* servers that cannot reach the control plane
    answered,   \* attempts the app answered 2xx
    decided,    \* how many times an outcome was decided
    decidedBy   \* the attempt whose answer or lapse decided it, or 0

app == <<routed, running, stops>>
vars == <<state, due, left, holder, attempts, inflight, sent, app, cut, answered, decided, decidedBy>>

None == "none"
Attempts == 1..MaxAttempts
Settled == state \in {"done", "dead"}
Limited == Naive # "endless"
Waiting == inflight \ sent

Init ==
    /\ state = "waiting"
    /\ due = 0
    /\ left = 0
    /\ holder = None
    /\ attempts = 0
    /\ inflight = {}
    /\ sent = {}
    /\ routed \in SUBSET Servers
    /\ running \in BOOLEAN  \* a job may be queued before anything of the app is live
    /\ stops = 0
    /\ cut = {}
    /\ answered = {}
    /\ decided = 0
    /\ decidedBy = 0

\* After a failed attempt: wait out the backoff, or die when it was the last.
Retry(by) ==
    IF attempts < MaxAttempts \/ ~Limited
    THEN /\ state' = "waiting"
         /\ due' = BackoffTicks
         /\ UNCHANGED <<decided, decidedBy>>
    ELSE /\ state' = "dead"
         /\ due' = 0
         /\ decided' = decided + 1
         /\ decidedBy' = by

Claim(s) ==
    /\ state = "waiting"
    /\ due = 0 \/ Naive = "early"
    /\ s \notin cut
    /\ running
    /\ state' = "delivering"
    /\ due' = 0
    /\ left' = LeaseTicks
    /\ holder' = s
    /\ attempts' = attempts + 1
    /\ inflight' = inflight \cup {<<s, attempts + 1>>}
    /\ UNCHANGED <<sent, app, cut, answered, decided, decidedBy>>

\* The holder's report is taken while the store still holds its attempt, even after its lease ran out, so a
\* slow answer spares a second delivery; any other report is dropped.
Holds(s, a) == state = "delivering" /\ holder = s /\ attempts = a
Taken(s, a) == Holds(s, a) \/ (Naive = "stale" /\ state \in {"waiting", "delivering"})

\* The wait for the table is not over: by the agent's own clock, which began with the claim.
InTime(s, a) == Holds(s, a) /\ LeaseTicks - left <= WaitTicks

Send(s, a) ==
    /\ <<s, a>> \in Waiting
    /\ s \in routed \/ Naive = "unrouted"
    /\ InTime(s, a) \/ Naive = "patient"
    /\ sent' = sent \cup {<<s, a>>}
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, app, cut, answered, decided, decidedBy>>

\* What the app, or the router in its place, answered; or that the wait ended with nothing sent.
Answer(s, a, ok) ==
    /\ <<s, a>> \in inflight
    /\ <<s, a>> \in sent \/ (~ok /\ ~InTime(s, a))
    /\ s \notin cut
    /\ inflight' = inflight \ {<<s, a>>}
    /\ sent' = sent \ {<<s, a>>}
    /\ answered' = IF ok THEN answered \cup {a} ELSE answered
    /\ IF Taken(s, a)
       THEN IF ok
            THEN /\ state' = "done"
                 /\ decided' = decided + 1
                 /\ decidedBy' = a
                 /\ UNCHANGED due
            ELSE Retry(a)
       ELSE UNCHANGED <<state, due, decided, decidedBy>>
    /\ UNCHANGED <<left, holder, attempts, app, cut>>

\* A lease that ran out with no report counts as a failed attempt.
Lapse ==
    /\ state = "delivering"
    /\ left = 0
    /\ Retry(attempts)
    /\ UNCHANGED <<left, holder, attempts, inflight, sent, app, cut, answered>>

Tick ==
    /\ \/ state = "delivering" /\ left > 0
       \/ state = "waiting" /\ due > 0
    /\ left' = IF state = "delivering" THEN left - 1 ELSE left
    /\ due' = IF state = "waiting" THEN due - 1 ELSE due
    /\ UNCHANGED <<state, holder, attempts, inflight, sent, app, cut, answered, decided, decidedBy>>

Crash(s) ==
    /\ \E d \in inflight : d[1] = s
    /\ inflight' = {d \in inflight : d[1] # s}
    /\ sent' = {d \in sent : d[1] # s}
    /\ cut' = cut \ {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, app, answered, decided, decidedBy>>

LoseNetwork(s) ==
    /\ s \notin cut
    /\ \E d \in inflight : d[1] = s
    /\ cut' = cut \cup {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, sent, app, answered, decided, decidedBy>>

Reconnect(s) ==
    /\ s \in cut
    /\ cut' = cut \ {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, sent, app, answered, decided, decidedBy>>

\* The team stops its app and starts it again, or the operator takes it down and puts it back. The first deployment of
\* an app to go live is a start too.
Stop ==
    /\ running
    /\ stops < MaxStops
    /\ running' = FALSE
    /\ stops' = stops + 1
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, sent, routed, cut, answered, decided, decidedBy>>

Start ==
    /\ ~running
    /\ running' = TRUE
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, sent, routed, stops, cut, answered, decided,
                   decidedBy>>

\* Some time after either, each server reads its table.
ReadTable(s) ==
    /\ s \notin cut
    /\ routed' = IF running THEN routed \cup {s} ELSE routed \ {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, sent, running, stops, cut, answered, decided,
                   decidedBy>>

\* Nothing left to happen: a place to rest, not a deadlock.
Rest == Settled /\ inflight = {} /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers : Claim(s) \/ Crash(s) \/ LoseNetwork(s) \/ Reconnect(s) \/ ReadTable(s)
    \/ \E s \in Servers, a \in 1..(MaxAttempts + 1) : Send(s, a)
    \/ \E s \in Servers, a \in 1..(MaxAttempts + 1), ok \in BOOLEAN : Answer(s, a, ok)
    \/ Lapse \/ Tick \/ Stop \/ Start \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Tick)
    /\ WF_vars(Lapse)
    /\ WF_vars(Start)
    /\ SF_vars(\E s \in Servers : Claim(s))
    /\ \A s \in Servers : WF_vars(Reconnect(s))

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in {"waiting", "delivering", "done", "dead"}
    /\ due \in 0..BackoffTicks
    /\ left \in 0..LeaseTicks
    /\ holder \in Servers \cup {None}
    /\ inflight \subseteq Servers \X Attempts
    /\ sent \subseteq inflight
    /\ routed \subseteq Servers
    /\ running \in BOOLEAN
    /\ stops \in 0..MaxStops
    /\ cut \subseteq Servers
    /\ answered \subseteq Attempts

\* A job is never delivered more often than it allows.
AttemptsWithinLimit == attempts <= MaxAttempts

\* Its outcome is decided once.
DecidedOnce == decided <= 1

\* By the last attempt made: never by a delivery its successor replaced.
DecidedByLastAttempt == Settled => decidedBy = attempts

\* Done only when the app said so.
DoneMeansAnswered == state = "done" => answered # {}

\* A job is handed out only once its backoff has passed.
NeverEarly == [][attempts' > attempts => due = 0]_vars

\* A stopped app's job is handed to nobody.
NoneWhileStopped == [][attempts' > attempts => running]_vars

\* No delivery is sent while its server's table does not route the app: its router would answer in the app's place.
NeverSentUnrouted == [][\A d \in sent' \ sent : d[1] \in routed]_vars

\* Nor after its lease, when a successor may be under way.
SentUnderItsLease == [][\A d \in sent' \ sent : Holds(d[1], d[2]) /\ left > 0]_vars

\* An attempt is not used up while its delivery may still wait.
WaitUsesNoAttempt ==
    [][state = "delivering" /\ state' # "delivering" /\ <<holder, attempts>> \in Waiting
        => LeaseTicks - left > WaitTicks]_vars

\* A done or dead job stays so.
SettledStays == [][Settled => UNCHANGED state]_vars

\* Every job ends: done, or dead once its attempts ran out.
EveryJobSettles == <>Settled
=============================================================================
