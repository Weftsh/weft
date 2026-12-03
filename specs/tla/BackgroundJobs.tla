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
(* Naive picks a broken control plane, for the must-fail configs:          *)
(*   "stale"   accepts a report from any delivery still under way, not     *)
(*             only the attempt the store holds;                           *)
(*   "endless" retries without a limit;                                    *)
(*   "early"   hands a job out before its backoff has passed.              *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,        \* agents that may claim it (production moves between servers)
    MaxAttempts,
    LeaseTicks,
    BackoffTicks,
    Naive           \* "none", "stale", "endless" or "early"

VARIABLES
    state,      \* "waiting", "delivering", "done" or "dead"
    due,        \* ticks until a waiting job may be claimed
    left,       \* ticks left on the lease
    holder,     \* the server holding the lease, or None
    attempts,
    inflight,   \* deliveries under way at agents: <<server, attempt>>
    cut,        \* servers that cannot reach the control plane
    answered,   \* attempts the app answered 2xx
    decided,    \* how many times an outcome was decided
    decidedBy   \* the attempt whose answer or lapse decided it, or 0

vars == <<state, due, left, holder, attempts, inflight, cut, answered, decided, decidedBy>>

None == "none"
Attempts == 1..MaxAttempts
Settled == state \in {"done", "dead"}
Limited == Naive # "endless"

Init ==
    /\ state = "waiting"
    /\ due = 0
    /\ left = 0
    /\ holder = None
    /\ attempts = 0
    /\ inflight = {}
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
    /\ state' = "delivering"
    /\ due' = 0
    /\ left' = LeaseTicks
    /\ holder' = s
    /\ attempts' = attempts + 1
    /\ inflight' = inflight \cup {<<s, attempts + 1>>}
    /\ UNCHANGED <<cut, answered, decided, decidedBy>>

\* The holder's report is taken while the store still holds its attempt, even after its lease ran out, so a
\* slow answer spares a second delivery; any other report is dropped.
Holds(s, a) == state = "delivering" /\ holder = s /\ attempts = a
Taken(s, a) == Holds(s, a) \/ (Naive = "stale" /\ state \in {"waiting", "delivering"})

Answer(s, a, ok) ==
    /\ <<s, a>> \in inflight
    /\ s \notin cut
    /\ inflight' = inflight \ {<<s, a>>}
    /\ answered' = IF ok THEN answered \cup {a} ELSE answered
    /\ IF Taken(s, a)
       THEN IF ok
            THEN /\ state' = "done"
                 /\ decided' = decided + 1
                 /\ decidedBy' = a
                 /\ UNCHANGED due
            ELSE Retry(a)
       ELSE UNCHANGED <<state, due, decided, decidedBy>>
    /\ UNCHANGED <<left, holder, attempts, cut>>

\* A lease that ran out with no report counts as a failed attempt.
Lapse ==
    /\ state = "delivering"
    /\ left = 0
    /\ Retry(attempts)
    /\ UNCHANGED <<left, holder, attempts, inflight, cut, answered>>

Tick ==
    /\ \/ state = "delivering" /\ left > 0
       \/ state = "waiting" /\ due > 0
    /\ left' = IF state = "delivering" THEN left - 1 ELSE left
    /\ due' = IF state = "waiting" THEN due - 1 ELSE due
    /\ UNCHANGED <<state, holder, attempts, inflight, cut, answered, decided, decidedBy>>

Crash(s) ==
    /\ \E d \in inflight : d[1] = s
    /\ inflight' = {d \in inflight : d[1] # s}
    /\ cut' = cut \ {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, answered, decided, decidedBy>>

LoseNetwork(s) ==
    /\ s \notin cut
    /\ \E d \in inflight : d[1] = s
    /\ cut' = cut \cup {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, answered, decided, decidedBy>>

Reconnect(s) ==
    /\ s \in cut
    /\ cut' = cut \ {s}
    /\ UNCHANGED <<state, due, left, holder, attempts, inflight, answered, decided, decidedBy>>

\* Nothing left to happen: a place to rest, not a deadlock.
Rest == Settled /\ inflight = {} /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers : Claim(s) \/ Crash(s) \/ LoseNetwork(s) \/ Reconnect(s)
    \/ \E s \in Servers, a \in 1..(MaxAttempts + 1), ok \in BOOLEAN : Answer(s, a, ok)
    \/ Lapse \/ Tick \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Tick)
    /\ WF_vars(Lapse)
    /\ SF_vars(\E s \in Servers : Claim(s))
    /\ \A s \in Servers : WF_vars(Reconnect(s))

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in {"waiting", "delivering", "done", "dead"}
    /\ due \in 0..BackoffTicks
    /\ left \in 0..LeaseTicks
    /\ holder \in Servers \cup {None}
    /\ inflight \subseteq Servers \X Attempts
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

\* A done or dead job stays so.
SettledStays == [][Settled => UNCHANGED state]_vars

\* Every job ends: done, or dead once its attempts ran out.
EveryJobSettles == <>Settled
=============================================================================
