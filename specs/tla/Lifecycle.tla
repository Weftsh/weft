----------------------------- MODULE Lifecycle -----------------------------
(***************************************************************************)
(* The app lifecycle on customer servers: build, serve, go idle, freeze to  *)
(* the bucket, wake on a request (possibly on another server), fail, and   *)
(* keep serving unmanaged when a hosted subscription lapses.               *)
(*                                                                         *)
(* Mirrors crates/domain/src/lifecycle.rs. The `Transitions` set between   *)
(* the BEGIN and END markers is read by                                    *)
(* crates/domain/src/lifecycle_conformance.rs and must equal the Rust      *)
(* table exactly. Every state change below goes through `Go`, so the model *)
(* can only take steps the table allows.                                   *)
(*                                                                         *)
(* Assumptions: the agent reports a process stopped only once it is; an    *)
(* upload is confirmed only once the object is durable in the bucket; the  *)
(* control plane never re-places a live app (an offline server keeps its   *)
(* apps, it does not lose them).                                           *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals

CONSTANTS
    Servers,    \* the team's servers the app may be placed on
    Requests,   \* requests that may arrive, each once
    Naive       \* TRUE: mark Frozen when the checkpoint starts, before the upload is confirmed

VARIABLES
    state,          \* the app's lifecycle state, as the control plane records it
    home,           \* the server the app is placed on, or NoServer
    live,           \* live[s]: a process of the app is running on server s
    snapshot,       \* the newest snapshot in the bucket: "none", "valid" (current) or "stale"
    checkpointing,  \* a checkpoint has been taken and its upload is in flight
    req             \* req[r]: "new", "held" (at the router), "served" or "retry" (a retryable 503)

vars == <<state, home, live, snapshot, checkpointing, req>>

NoServer == "none"

States == {"Building", "Running", "Idle", "Frozen", "Waking", "Failed", "Unmanaged"}

\* BEGIN TRANSITIONS
Transitions == {
    <<"Building", "BuildSucceeded", "Running">>,
    <<"Building", "BuildFailed", "Failed">>,
    <<"Failed", "Deployed", "Building">>,
    <<"Running", "IdleTimeout", "Idle">>,
    <<"Idle", "RequestArrived", "Running">>,
    <<"Idle", "SnapshotStored", "Frozen">>,
    <<"Frozen", "RequestArrived", "Waking">>,
    <<"Waking", "Restored", "Running">>,
    <<"Waking", "ColdStarted", "Running">>,
    <<"Waking", "StartFailed", "Failed">>,
    <<"Running", "Crashed", "Failed">>,
    <<"Idle", "Crashed", "Failed">>,
    <<"Unmanaged", "Crashed", "Failed">>,
    <<"Running", "SubscriptionLapsed", "Unmanaged">>,
    <<"Unmanaged", "SubscriptionRenewed", "Running">>
}
\* END TRANSITIONS

\* A lifecycle step, allowed only if the table has it.
Go(event, to) == <<state, event, to>> \in Transitions /\ state' = to

\* Once the app runs again, any snapshot in the bucket is behind it.
Aged(s) == IF s = "none" THEN "none" ELSE "stale"

ServeHeld == [r \in Requests |-> IF req[r] = "held" THEN "served" ELSE req[r]]
RetryHeld == [r \in Requests |-> IF req[r] = "held" THEN "retry" ELSE req[r]]

Init ==
    /\ state = "Building"
    /\ home = NoServer
    /\ live = [s \in Servers |-> FALSE]
    /\ snapshot = "none"
    /\ checkpointing = FALSE
    /\ req = [r \in Requests |-> "new"]

BuildSucceeds(s) ==
    /\ Go("BuildSucceeded", "Running")
    /\ home' = s
    /\ live' = [live EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<snapshot, checkpointing, req>>

BuildFails ==
    /\ Go("BuildFailed", "Failed")
    /\ UNCHANGED <<home, live, snapshot, checkpointing, req>>

\* A new deploy of a failed app: a new revision, so no old snapshot may be restored into it.
Redeploy ==
    /\ Go("Deployed", "Building")
    /\ home' = NoServer
    /\ snapshot' = "none"
    /\ UNCHANGED <<live, checkpointing, req>>

GoIdle ==
    /\ Go("IdleTimeout", "Idle")
    /\ UNCHANGED <<home, live, snapshot, checkpointing, req>>

\* The agent checkpoints the process to local disk, stops it and starts the upload.
StartCheckpoint ==
    /\ state = "Idle"
    /\ ~checkpointing
    /\ live[home]
    /\ checkpointing' = TRUE
    /\ live' = [live EXCEPT ![home] = FALSE]
    /\ IF Naive THEN Go("SnapshotStored", "Frozen") ELSE UNCHANGED state
    /\ UNCHANGED <<home, snapshot, req>>

\* The upload is confirmed durable: only now does the app become Frozen.
SnapshotStored ==
    /\ checkpointing
    /\ IF Naive THEN UNCHANGED state ELSE Go("SnapshotStored", "Frozen")
    /\ snapshot' = "valid"
    /\ checkpointing' = FALSE
    /\ UNCHANGED <<home, live, req>>

Arrive(r) ==
    /\ req[r] = "new"
    /\ CASE state \in {"Running", "Unmanaged"} ->
              /\ req' = [req EXCEPT ![r] = "served"]
              /\ UNCHANGED <<state, home, live, snapshot, checkpointing>>
         [] state = "Idle" ->
              \* Busy again: if the process was already checkpointed, restore it from local disk
              \* and abandon the upload.
              /\ Go("RequestArrived", "Running")
              /\ live' = [live EXCEPT ![home] = TRUE]
              /\ checkpointing' = FALSE
              /\ snapshot' = Aged(snapshot)
              /\ req' = [req EXCEPT ![r] = "served"]
              /\ UNCHANGED home
         [] state = "Frozen" ->
              \* Hold the request and wake the app wherever placement chooses.
              /\ Go("RequestArrived", "Waking")
              /\ \E s \in Servers : home' = s
              /\ req' = [req EXCEPT ![r] = "held"]
              /\ UNCHANGED <<live, snapshot, checkpointing>>
         [] state = "Waking" ->
              /\ req' = [req EXCEPT ![r] = "held"]
              /\ UNCHANGED <<state, home, live, snapshot, checkpointing>>
         [] state \in {"Building", "Failed"} ->
              /\ req' = [req EXCEPT ![r] = "retry"]
              /\ UNCHANGED <<state, home, live, snapshot, checkpointing>>

Restore ==
    /\ snapshot = "valid"
    /\ Go("Restored", "Running")
    /\ live' = [live EXCEPT ![home] = TRUE]
    /\ snapshot' = "stale"
    /\ req' = ServeHeld
    /\ UNCHANGED <<home, checkpointing>>

\* The spin-down fallback: no valid snapshot, so start from the image.
ColdStart ==
    /\ snapshot # "valid"
    /\ Go("ColdStarted", "Running")
    /\ live' = [live EXCEPT ![home] = TRUE]
    /\ snapshot' = Aged(snapshot)
    /\ req' = ServeHeld
    /\ UNCHANGED <<home, checkpointing>>

WakeFails ==
    /\ Go("StartFailed", "Failed")
    /\ home' = NoServer
    /\ req' = RetryHeld
    /\ UNCHANGED <<live, snapshot, checkpointing>>

\* The router's hard timeout: a held request gets a retryable 503 while the wake carries on.
TimeOut(r) ==
    /\ state = "Waking"
    /\ req[r] = "held"
    /\ req' = [req EXCEPT ![r] = "retry"]
    /\ UNCHANGED <<state, home, live, snapshot, checkpointing>>

Crash ==
    /\ home # NoServer
    /\ live[home]
    /\ Go("Crashed", "Failed")
    /\ live' = [live EXCEPT ![home] = FALSE]
    /\ home' = NoServer
    /\ UNCHANGED <<snapshot, checkpointing, req>>

Lapse ==
    /\ Go("SubscriptionLapsed", "Unmanaged")
    /\ UNCHANGED <<home, live, snapshot, checkpointing, req>>

Renew ==
    /\ Go("SubscriptionRenewed", "Running")
    /\ UNCHANGED <<home, live, snapshot, checkpointing, req>>

\* Every request has been answered: a place to rest, not a deadlock.
Settled == \A r \in Requests : req[r] \in {"served", "retry"}
Rest == Settled /\ UNCHANGED vars

Next ==
    \/ \E s \in Servers : BuildSucceeds(s)
    \/ BuildFails \/ Redeploy \/ GoIdle \/ StartCheckpoint \/ SnapshotStored
    \/ \E r \in Requests : Arrive(r) \/ TimeOut(r)
    \/ Restore \/ ColdStart \/ WakeFails \/ Crash \/ Lapse \/ Renew
    \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A r \in Requests : WF_vars(TimeOut(r))
    /\ WF_vars(Restore)
    /\ WF_vars(ColdStart)

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in States
    /\ home \in Servers \cup {NoServer}
    /\ live \in [Servers -> BOOLEAN]
    /\ snapshot \in {"none", "valid", "stale"}
    /\ checkpointing \in BOOLEAN
    /\ req \in [Requests -> {"new", "held", "served", "retry"}]

\* An app is never running on two servers.
OneLiveInstance == Cardinality({s \in Servers : live[s]}) <= 1

\* A process runs only where the app is placed.
LiveOnlyAtHome == \A s \in Servers : live[s] => s = home

\* What the router serves has a process behind it.
ServingIsLive == state \in {"Running", "Unmanaged"} => home # NoServer /\ live[home]

\* Frozen implies a valid snapshot exists.
FrozenHasValidSnapshot == state = "Frozen" => snapshot = "valid"

\* Nothing runs for an app that is building, frozen, waking or failed.
NothingLiveWhenStopped ==
    state \in {"Building", "Frozen", "Waking", "Failed"} => \A s \in Servers : ~live[s]

\* Requests are held only while a wake is under way.
HeldOnlyWhileWaking == \A r \in Requests : req[r] = "held" => state = "Waking"

\* A held request is served or gets a retryable error, never dropped.
HeldRequestsAreAnswered ==
    \A r \in Requests : req[r] = "held" ~> req[r] \in {"served", "retry"}
=============================================================================
