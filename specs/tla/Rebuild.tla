------------------------------ MODULE Rebuild ------------------------------
(***************************************************************************)
(* A server building again a revision it is routed to and has no build of *)
(* (decisions 0036 and 0039; crates/application/src/rebuilds.rs,           *)
(* bins/agent/src/missing.rs). The server's data folder may be lost and    *)
(* made anew, more than once. With every request for work the agent says  *)
(* what it lacks; control planes, more than one at a time, queue a rebuild *)
(* job under a key: once per key, however often it is asked. The agent    *)
(* works one job at a time; a failed build gives up at once, a lease that *)
(* ran out is tried again until the last attempt. A build lands in the     *)
(* folder the agent has when it finishes; a folder lost meanwhile loses it.*)
(*                                                                         *)
(* The key names the folder and the round, a ten-minute window of the      *)
(* clock that a plane reads when it is asked and may act on late, so a     *)
(* rebuild that gave up is asked for under a new key in a later round. And *)
(* the queue holds at most one queued or running rebuild of a folder,      *)
(* whatever its round (JobKind::pending_key), so a slow one is not built   *)
(* twice.                                                                  *)
(*                                                                         *)
(* A revision deployed from a folder has no commit to be built from        *)
(* (decision 0096). Its build is only taken, from the team's bucket, where *)
(* the server that built it sends its copy on a thread of its own, late,   *)
(* again, or never, and where any server of the team may write over it. An *)
(* attempt that finds no copy the control plane sealed (decision 0227)     *)
(* gives up at once, and says so. What a revision with a commit finds in   *)
(* the bucket is left out: it is built from its commit where that is not   *)
(* taken, so either way the code is the same (BuildServers.tla).           *)
(*                                                                         *)
(* Variant "noretry" keys by folder alone, as decision 0036 first did;     *)
(* "twice" keys by folder and round with nothing holding a folder to one   *)
(* job at a time; "branch" builds the tip of the branch where the bucket   *)
(* has no copy to take.                                                    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    MaxFolders,  \* the server's data folder is made anew at most this many times
    MaxAttempts, \* attempts a job makes before it gives up
    MaxFailures, \* failed attempts in one behaviour, at most: the outside world recovers
    MaxRounds,   \* rounds the clock passes through, at most
    Planes,      \* control-plane instances answering the agent
    Commits,     \* whether the revision may have a commit to be built from: TRUE, FALSE or either
    Variant      \* "safe", or one of the broken ones above

VARIABLES
    folder,   \* the server's data folder now
    round,    \* the round the clock is in
    built,    \* the revision's build is in that folder
    jobs,     \* queued jobs, by key <<folder, round>>: [state, attempts]
    asked,    \* asked[p]: the key plane p is about to queue a rebuild under, or None
    working,  \* the key of the job the agent is working on, or None
    failures, \* failed attempts so far
    commit,   \* whether the revision has a commit
    kept,     \* what the bucket holds as a folder's build: "none", a "sealed" copy, or an "unsealed" one
    strayed   \* the server has run what was not built from the revision

bucket == <<commit, kept, strayed>>
vars == <<folder, round, built, jobs, asked, working, failures, bucket>>

None == <<0, 0>>
AllKeys == (1..MaxFolders) \X (1..MaxRounds)
Keys == DOMAIN jobs
Pending(k) == jobs[k].state \in {"queued", "leased"}

TypeOK ==
    /\ folder \in 1..MaxFolders
    /\ round \in 1..MaxRounds
    /\ built \in BOOLEAN
    /\ Keys \subseteq AllKeys
    /\ \A k \in Keys : jobs[k].state \in {"queued", "leased", "done", "failed"} /\ jobs[k].attempts \in 0..MaxAttempts
    /\ asked \in [Planes -> AllKeys \cup {None}]
    /\ working \in AllKeys \cup {None}
    /\ failures \in 0..MaxFailures
    /\ commit \in BOOLEAN /\ kept \in {"none", "sealed", "unsealed"} /\ strayed \in BOOLEAN

Init ==
    /\ folder = 1
    /\ round = 1
    /\ built = FALSE
    /\ jobs = [k \in {} |-> [state |-> "queued", attempts |-> 0]]
    /\ asked = [p \in Planes |-> None]
    /\ working = None
    /\ failures = 0
    /\ commit \in Commits /\ kept = "none" /\ strayed = FALSE

\* The agent asks for work and says it lacks the build; a plane reads the clock and will queue a rebuild.
Ask(p) ==
    /\ ~built /\ asked[p] = None
    /\ asked' = [asked EXCEPT ![p] = <<folder, IF Variant = "noretry" THEN 1 ELSE round>>]
    /\ UNCHANGED <<folder, round, built, jobs, working, failures, bucket>>

\* The job queue's insert-if-absent (JobQueue::enqueue): a key already there is the same job, and so is a
\* queued or running rebuild of the same folder from another round.
Enqueue(p) ==
    LET k == asked[p]
        busy == Variant = "safe" /\ \E j \in Keys : j[1] = k[1] /\ Pending(j)
    IN
    /\ k # None
    /\ jobs' = IF k \in Keys \/ busy THEN jobs
               ELSE [j \in Keys \cup {k} |-> IF j = k THEN [state |-> "queued", attempts |-> 0] ELSE jobs[j]]
    /\ asked' = [asked EXCEPT ![p] = None]
    /\ UNCHANGED <<folder, round, built, working, failures, bucket>>

\* The agent claims a queued rebuild meant for the folder it has (only that server may take it).
Claim(k) ==
    /\ working = None /\ k \in Keys /\ jobs[k].state = "queued" /\ k[1] = folder
    /\ jobs' = [jobs EXCEPT ![k] = [state |-> "leased", attempts |-> jobs[k].attempts + 1]]
    /\ working' = k
    /\ UNCHANGED <<folder, round, built, asked, failures, bucket>>

\* Whether an attempt has the revision to build, or its build to take.
CanBeMade == commit \/ kept = "sealed"

\* The attempt builds, or takes the build; it lands in the folder there is now.
Succeed ==
    /\ working # None
    /\ CanBeMade \/ Variant = "branch"
    /\ strayed' = (strayed \/ ~CanBeMade)
    /\ jobs' = [jobs EXCEPT ![working].state = "done"]
    /\ built' = (working[1] = folder)
    /\ working' = None
    /\ UNCHANGED <<folder, round, asked, failures, commit, kept>>

\* The attempt finds nothing it may take, and nothing to build from: the agent says so, and the job gives up at once.
Refuse ==
    /\ working # None /\ ~CanBeMade /\ Variant # "branch"
    /\ jobs' = [jobs EXCEPT ![working].state = "failed"]
    /\ working' = None
    /\ UNCHANGED <<folder, round, built, asked, failures, bucket>>

\* The server that built it sends its copy, sealed: on a thread, and again later. Nothing says that it ever arrives.
Keep ==
    /\ ~commit /\ kept # "sealed"
    /\ kept' = "sealed"
    /\ UNCHANGED <<folder, round, built, jobs, asked, working, failures, commit, strayed>>

\* Another server of the team, or whoever took one, writes something of its own there.
Spoil ==
    /\ ~commit /\ kept # "unsealed"
    /\ kept' = "unsealed"
    /\ UNCHANGED <<folder, round, built, jobs, asked, working, failures, commit, strayed>>

\* The attempt fails. The agent reports a failed build (the repository unreachable, a full disk) and the job
\* gives up at once; or the agent goes quiet, its lease runs out, and the job is tried again until its last
\* attempt (weft_domain::Lease).
Fail ==
    /\ working # None /\ failures < MaxFailures
    /\ \E reported \in BOOLEAN :
        jobs' = [jobs EXCEPT ![working].state =
                    IF reported \/ jobs[working].attempts >= MaxAttempts THEN "failed" ELSE "queued"]
    /\ working' = None
    /\ failures' = failures + 1
    /\ UNCHANGED <<folder, round, built, asked, bucket>>

\* The folder is lost and made anew (a disk replaced, the server reinstalled): what was built there is gone.
Lose ==
    /\ folder < MaxFolders
    /\ folder' = folder + 1
    /\ built' = FALSE
    /\ UNCHANGED <<round, jobs, asked, working, failures, bucket>>

\* Ten minutes pass. Past the model's last round the clock goes on, but only what gave up in that round
\* would notice: its keys are free again, as a new round's would be.
Tick ==
    \/ /\ round < MaxRounds
       /\ round' = round + 1
       /\ UNCHANGED <<folder, built, jobs, asked, working, failures, bucket>>
    \/ /\ round = MaxRounds
       /\ \E k \in Keys : k[2] = MaxRounds /\ jobs[k].state = "failed"
       /\ jobs' = [k \in {j \in Keys : j[2] # MaxRounds \/ jobs[j].state # "failed"} |-> jobs[k]]
       /\ UNCHANGED <<folder, round, built, asked, working, failures, bucket>>

Next ==
    \/ \E p \in Planes : Ask(p) \/ Enqueue(p)
    \/ \E k \in Keys : Claim(k)
    \/ Succeed \/ Refuse \/ Fail \/ Lose \/ Tick \/ Keep \/ Spoil

Fairness ==
    /\ \A p \in Planes : WF_vars(Ask(p)) /\ WF_vars(Enqueue(p))
    /\ WF_vars(\E k \in Keys : Claim(k))
    /\ WF_vars(Succeed \/ Refuse)
    /\ WF_vars(Tick)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* A build counts only in the folder it was made in: a folder lost while it built does not have it.
BuiltWhereItLanded == built => \E k \in Keys : k[1] = folder /\ jobs[k].state = "done"

\* The agent never builds for a folder it does not have.
WorksOnlyForItsFolder == working # None => working[1] <= folder

\* A folder's rebuild is never queued or running twice at once: a slow one is not built again beside itself.
OneAtATime == \A j, k \in Keys : (j # k /\ j[1] = k[1] /\ Pending(j)) => ~Pending(k)

\* The server runs only what was built from the revision: never the tip of its branch, nor what nobody sealed.
RunsWhatWasDeployed == ~strayed

\* The server ends up with its build, whatever failed and however often its folder was lost: a revision with no commit
\* once its copy is in the bucket to stay, however late it came.
EventuallyBuilt == (commit \/ <>[](kept = "sealed")) => <>[]built
=============================================================================
