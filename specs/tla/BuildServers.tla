---------------------------- MODULE BuildServers ----------------------------
(***************************************************************************)
(* A deploy built on one of the team's build servers and run on the server *)
(* its app is placed on, which is not labelled build (decision 0094;       *)
(* crates/application/src/builds.rs, crates/application/src/prebuilds.rs). *)
(* The deploy's own job is claimed only by the app's server, as ever       *)
(* (Placement.tla): it ends the deployment. While a build server of the    *)
(* team is online and the team has a bucket, a prebuild job is queued      *)
(* beside it under the revision's key; any online build server may claim   *)
(* it, while the deploy's job waits, and builds the revision, keeping it   *)
(* in the bucket (an upload may fail). The app's server takes its job once *)
(* the prebuild is over: it restores what the bucket holds, or builds it   *)
(* itself when the bucket holds nothing; a prebuild that failed fails the  *)
(* deploy without a build on the app's server. With no build server online *)
(* the app's server builds as it always did. A build server that goes      *)
(* quiet loses its lease, and the prebuild is tried again until its last   *)
(* attempt. Every server of the team, one taken or removed since among     *)
(* them, can write over what the bucket holds at any time; the app's       *)
(* server takes only what the control plane sealed for the server that     *)
(* built it (decision 0227, bins/agent/src/sealed.rs), and builds it *)
(* itself otherwise.                                                       *)
(*                                                                         *)
(* Variant "ready" makes the deployment ready when the prebuild is done,   *)
(* before its server has it; "eager" lets the app's server claim its job   *)
(* while a prebuild is still to come; "retry" has the app's server build a *)
(* revision whose prebuild failed; "waits" has it wait for the prebuild    *)
(* even when no build server is online; "stale" lets a build server claim *)
(* the prebuild after the deploy's job was taken; "unchecked" has it run   *)
(* whatever the bucket holds.                                              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    BuildServers, \* the team's servers labelled build
    MaxAttempts,  \* attempts a job makes before it gives up
    MaxFlaps,     \* times a build server goes offline or comes back, at most
    Variant       \* "safe", "ready", "eager", "retry", "waits", "stale" or "unchecked"

VARIABLES
    code,      \* "good" or "bad": whether the revision builds, wherever it is built
    online,    \* online[b]: build server b called in lately
    flaps,     \* how often a build server went offline or came back
    deploy,    \* the deploy's job: "queued", "leased", "done" or "failed"
    pre,       \* the prebuild job: [state, holder, attempts]
    kept,      \* what the bucket holds as the revision's build: "none", the "genuine" one, or a "forged" one
    has,       \* the app's server has the build
    compiled,  \* the app's server built the revision from its source
    note,      \* why the app's server took its job: "", "alone", "notkept" or "taken"
    fooled,    \* the app's server runs what no server built from the revision
    late,      \* a build server claimed the prebuild after the deploy's job had been claimed
    revision   \* the deployment: "building", "ready" or "failed"

vars == <<code, online, flaps, deploy, pre, kept, has, compiled, fooled, note, late, revision>>

Nobody == "nobody"
Elsewhere == \E b \in BuildServers : online[b]
Over == pre.state \in {"done", "failed"}

TypeOK ==
    /\ code \in {"good", "bad"}
    /\ online \in [BuildServers -> BOOLEAN]
    /\ flaps \in 0..MaxFlaps
    /\ deploy \in {"queued", "leased", "done", "failed"}
    /\ pre.state \in {"none", "queued", "leased", "done", "failed"}
    /\ pre.holder \in BuildServers \cup {Nobody}
    /\ pre.attempts \in 0..MaxAttempts
    /\ kept \in {"none", "genuine", "forged"} /\ fooled \in BOOLEAN
    /\ has \in BOOLEAN /\ compiled \in BOOLEAN /\ late \in BOOLEAN
    /\ note \in {"", "alone", "notkept", "taken"}
    /\ revision \in {"building", "ready", "failed"}

Init ==
    /\ code \in {"good", "bad"}
    /\ online \in [BuildServers -> BOOLEAN]
    /\ flaps = 0
    /\ deploy = "queued"
    /\ pre = [state |-> "none", holder |-> Nobody, attempts |-> 0]
    /\ kept = "none" /\ has = FALSE /\ compiled = FALSE /\ fooled = FALSE /\ late = FALSE
    /\ note = ""
    /\ revision = "building"

\* Any claim by a server of the team first queues the prebuild, once by its key, while a build server is online
\* and the deploy's job waits.
Queue ==
    /\ deploy = "queued" /\ pre.state = "none" /\ Elsewhere
    /\ pre' = [pre EXCEPT !.state = "queued"]
    /\ UNCHANGED <<code, online, flaps, deploy, kept, has, compiled, fooled, note, late, revision>>

\* An online build server claims the prebuild, only while the deploy's job waits.
ClaimPre(b) ==
    /\ online[b] /\ pre.state = "queued"
    /\ (Variant = "stale" \/ deploy = "queued")
    /\ late' = (late \/ deploy # "queued")
    /\ pre' = [state |-> "leased", holder |-> b, attempts |-> pre.attempts + 1]
    /\ UNCHANGED <<code, online, flaps, deploy, kept, has, compiled, fooled, note, revision>>

\* The build server builds: a good revision is kept in the bucket unless the upload fails, which still ends the
\* prebuild well; a bad one fails, and the build server says why.
FinishPre(b) ==
    /\ pre.holder = b /\ pre.state = "leased" /\ online[b]
    /\ IF code = "good"
          THEN /\ pre' = [pre EXCEPT !.state = "done", !.holder = Nobody]
               /\ kept' \in {kept, "genuine"}
               /\ revision' = IF Variant = "ready" /\ revision = "building" THEN "ready" ELSE revision
          ELSE /\ pre' = [pre EXCEPT !.state = "failed", !.holder = Nobody]
               /\ UNCHANGED <<kept, revision>>
    /\ UNCHANGED <<code, online, flaps, deploy, has, compiled, fooled, note, late>>

\* A build server that went quiet loses its lease: the prebuild is tried again, or gives up after its last attempt.
RunOut(b) ==
    /\ pre.holder = b /\ pre.state = "leased" /\ ~online[b]
    /\ pre' = [state |-> IF pre.attempts >= MaxAttempts THEN "failed" ELSE "queued",
               holder |-> Nobody, attempts |-> pre.attempts]
    /\ UNCHANGED <<code, online, flaps, deploy, kept, has, compiled, fooled, note, late, revision>>

\* A build server goes offline or comes back.
Flap(b) ==
    /\ flaps < MaxFlaps
    /\ online' = [online EXCEPT ![b] = ~online[b]]
    /\ flaps' = flaps + 1
    /\ UNCHANGED <<code, deploy, pre, kept, has, compiled, fooled, note, late, revision>>

\* Another server of the team, or whoever took one, writes something of its own where the build is kept.
Forge ==
    /\ deploy \in {"queued", "leased"} /\ kept # "forged"
    /\ kept' = "forged"
    /\ UNCHANGED <<code, online, flaps, deploy, pre, has, compiled, fooled, note, late, revision>>

\* When the app's server may take the deploy's job.
MayClaim ==
    CASE Variant = "eager" -> TRUE
      [] Variant = "waits" -> Over \/ (pre.state = "none" /\ ~Elsewhere)
      [] OTHER -> Over \/ ~Elsewhere

\* The app's server claims its job. One whose prebuild failed is failed then and there, with the prebuild's reason.
ClaimDeploy ==
    /\ deploy = "queued" /\ MayClaim
    /\ IF pre.state = "failed" /\ Variant # "retry"
          THEN /\ deploy' = "failed" /\ revision' = "failed"
               /\ UNCHANGED note
          ELSE /\ deploy' = "leased"
               /\ note' = CASE pre.state = "done" /\ kept = "genuine" -> "taken"
                            [] pre.state = "done" -> "notkept"
                            [] ~Elsewhere -> "alone"
                            [] OTHER -> ""
               /\ UNCHANGED revision
    /\ UNCHANGED <<code, online, flaps, pre, kept, has, compiled, fooled, late>>

\* What of the bucket the app's server takes.
Takes == kept = "genuine" \/ (Variant = "unchecked" /\ kept = "forged")

\* The app's server works its job: the build from the bucket when it is there, sealed, or built here.
FinishDeploy ==
    /\ deploy = "leased"
    /\ fooled' = (Takes /\ kept = "forged")
    /\ IF Takes
          THEN /\ has' = TRUE /\ deploy' = "done"
               /\ revision' = IF revision = "building" THEN "ready" ELSE revision
               /\ UNCHANGED compiled
          ELSE /\ compiled' = TRUE
               /\ has' = (code = "good")
               /\ deploy' = IF code = "good" THEN "done" ELSE "failed"
               /\ revision' = IF revision # "building" THEN revision
                              ELSE IF code = "good" THEN "ready" ELSE "failed"
    /\ UNCHANGED <<code, online, flaps, pre, kept, note, late>>

Next ==
    \/ Queue \/ ClaimDeploy \/ FinishDeploy \/ Forge
    \/ \E b \in BuildServers : ClaimPre(b) \/ FinishPre(b) \/ RunOut(b) \/ Flap(b)

Fairness ==
    /\ WF_vars(Queue) /\ WF_vars(ClaimDeploy) /\ WF_vars(FinishDeploy)
    /\ \A b \in BuildServers : WF_vars(ClaimPre(b)) /\ WF_vars(FinishPre(b)) /\ WF_vars(RunOut(b))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* A deployment is ready only once the server that runs it has its build.
ReadyMeansTaken == revision = "ready" => has

\* The app's server runs the build a server made of the revision, whatever else was put where it is kept.
RunsOnlyWhatWasBuilt == ~fooled

\* The app's server builds from source only when no build server was online as it took its job, or the bucket
\* did not get the build server's, or no longer holds it: never beside a build server's build, nor again after one
\* failed.
CompilesOnlyWhenItMust == compiled => note \in {"alone", "notkept"} \/ kept = "forged"

\* A build server never builds a revision whose server has already taken its job.
PrebuildsOnlyWhileWaiting == ~late

\* Every deploy ends, ready or failed, whatever its build servers do.
EventuallyEnds == <>(revision # "building")
=============================================================================
