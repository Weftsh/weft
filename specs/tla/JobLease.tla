------------------------------ MODULE JobLease ------------------------------
(***************************************************************************)
(* One job handed to agents under leases (crates/domain/src/job.rs).       *)
(*                                                                         *)
(* Agents claim the job, renew while they work, finish it, crash, or lose  *)
(* the network and come back later. Time is the lease's ticks remaining,   *)
(* so the model stays finite. A lease that runs out puts the job back,     *)
(* until MaxAttempts; renewals are capped per attempt (the job's time      *)
(* limit), so a hung agent cannot hold the job for ever.                   *)
(*                                                                         *)
(* Naive = TRUE: the control plane accepts a report from any agent that    *)
(* was working on the job, without checking it still holds a live lease.   *)
(*                                                                         *)
(* An agent whose report was taken may never hear so, and sends it again.  *)
(* A finished job takes such a retry, applying what it says again, from    *)
(* the agent it ended under alone. AnyOnceFinished = TRUE: from any agent  *)
(* that was working on it, as the code did while a finished job did not    *)
(* say whose it was.                                                       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,        \* agents that may claim the job
    MaxAttempts,
    MaxRenewals,
    LeaseTicks,     \* a lease's length, in ticks
    Naive,
    AnyOnceFinished

VARIABLES
    state,      \* "queued", "leased", "succeeded" or "failed"
    holder,     \* the server holding the lease, or None
    left,       \* ticks left on the lease
    attempts,
    renewals,   \* renewals in the current attempt
    working,    \* servers that believe they are working on the job
    cut,        \* servers that cannot reach the control plane
    accepted,   \* reports the control plane has accepted
    applied     \* servers whose word on the finished job was applied

vars == <<state, holder, left, attempts, renewals, working, cut, accepted, applied>>

None == "none"

Claimable == state = "queued" \/ (state = "leased" /\ left = 0 /\ attempts < MaxAttempts)
LiveHolder(s) == state = "leased" /\ holder = s /\ left > 0

Init ==
    /\ state = "queued"
    /\ holder = None
    /\ left = 0
    /\ attempts = 0
    /\ renewals = 0
    /\ working = {}
    /\ cut = {}
    /\ accepted = 0
    /\ applied = {}

Claim(s) ==
    /\ Claimable
    /\ s \notin cut
    /\ state' = "leased"
    /\ holder' = s
    /\ left' = LeaseTicks
    /\ attempts' = attempts + 1
    /\ renewals' = 0
    /\ working' = working \cup {s}
    /\ UNCHANGED <<cut, accepted, applied>>

Renew(s) ==
    /\ s \in working
    /\ s \notin cut
    /\ LiveHolder(s)
    /\ renewals < MaxRenewals
    /\ left' = LeaseTicks
    /\ renewals' = renewals + 1
    /\ UNCHANGED <<state, holder, attempts, working, cut, accepted, applied>>

Settled == state \in {"succeeded", "failed"}

\* The agent reports; the control plane accepts only from the live holder (or, naively, from anyone working). One that
\* never hears the answer still believes it is working, and reports again. `holder` stays once the job has ended.
Finish(s, ok, heard) ==
    /\ s \in working
    /\ s \notin cut
    /\ working' = IF heard THEN working \ {s} ELSE working
    /\ IF LiveHolder(s) \/ (Naive /\ state # "queued")
       THEN /\ state' = IF ok THEN "succeeded" ELSE "failed"
            /\ accepted' = accepted + 1
            /\ applied' = applied \cup {s}
       ELSE /\ UNCHANGED <<state, accepted>>
            /\ applied' = IF Settled /\ ok = (state = "succeeded") /\ (holder = s \/ AnyOnceFinished)
                          THEN applied \cup {s} ELSE applied
    /\ UNCHANGED <<holder, left, attempts, renewals, cut>>

Tick ==
    /\ state = "leased"
    /\ left > 0
    /\ left' = left - 1
    /\ UNCHANGED <<state, holder, attempts, renewals, working, cut, accepted, applied>>

\* The last attempt's lease ran out: the job fails rather than wait for ever.
Expire ==
    /\ state = "leased"
    /\ left = 0
    /\ attempts >= MaxAttempts
    /\ state' = "failed"
    /\ UNCHANGED <<holder, left, attempts, renewals, working, cut, accepted, applied>>

Crash(s) ==
    /\ s \in working
    /\ working' = working \ {s}
    /\ cut' = cut \ {s}
    /\ UNCHANGED <<state, holder, left, attempts, renewals, accepted, applied>>

LoseNetwork(s) ==
    /\ s \in working \ cut
    /\ cut' = cut \cup {s}
    /\ UNCHANGED <<state, holder, left, attempts, renewals, working, accepted, applied>>

Reconnect(s) ==
    /\ s \in cut
    /\ cut' = cut \ {s}
    /\ UNCHANGED <<state, holder, left, attempts, renewals, working, accepted, applied>>

\* Nothing left to happen: a place to rest, not a deadlock.
Rest == Settled /\ working = {} /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers : Claim(s) \/ Renew(s) \/ Crash(s) \/ LoseNetwork(s) \/ Reconnect(s)
    \/ \E s \in Servers, ok, heard \in BOOLEAN : Finish(s, ok, heard)
    \/ Tick \/ Expire \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Tick)
    /\ WF_vars(Expire)
    \* Strong fairness: a network that keeps flapping enables claiming only now and then, and a job that is
    \* claimable again and again is eventually claimed.
    /\ SF_vars(\E s \in Servers : Claim(s))
    /\ \A s \in Servers : WF_vars(Reconnect(s))

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in {"queued", "leased", "succeeded", "failed"}
    /\ holder \in Servers \cup {None}
    /\ left \in 0..LeaseTicks
    /\ attempts \in 0..MaxAttempts
    /\ renewals \in 0..MaxRenewals
    /\ working \subseteq Servers
    /\ cut \subseteq working
    /\ applied \subseteq Servers

\* The job is never tried more often than allowed.
AttemptsWithinLimit == attempts <= MaxAttempts

\* A job's outcome is accepted once: a server that lost its lease cannot report over its successor.
AcceptedOnce == accepted <= 1

\* What is known of a finished job is one server's word: what it runs on, its warnings, the commit it built.
OneServersWord == Cardinality(applied) <= 1

\* Never two servers at work on the job at once: what a run needs (decision 0083), which allows one attempt. A build,
\* tried again when its server goes quiet, does not hold it: the quiet server may still be at work.
NeverRunTwice == Cardinality(working) <= 1

\* A finished job stays finished, whatever the agents do. The control plane alone puts back one that succeeded, when what
\* it built never reached it (Lease::again; Deploys.tla).
FinishedStays == [][Settled => UNCHANGED state]_vars

\* Every job ends: succeeded, or failed after its attempts ran out.
EveryJobSettles == <>Settled
=============================================================================
