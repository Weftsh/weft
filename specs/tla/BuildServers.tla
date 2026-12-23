---------------------------- MODULE BuildServers ----------------------------
(***************************************************************************)
(* The deploys of one app, the older one first, each built on another of   *)
(* the team's servers and run on the server the app is placed on (decision *)
(* 0094; crates/application/src/builds.rs,                                 *)
(* crates/application/src/prebuilds.rs). The team has a bucket.            *)
(* A deploy's own job is claimed only by the app's server, as ever         *)
(* (Placement.tla): it ends the deployment. Beside it a prebuild job is    *)
(* queued under the revision's key; an online server that builds for       *)
(* others and is not at work may claim it, while the deploy's job waits,   *)
(* and builds the revision, keeping it in the bucket (an upload may fail). *)
(* The app's server takes its job once the prebuild is over: it restores   *)
(* what the bucket holds, or builds it itself when the bucket holds        *)
(* nothing; a prebuild whose build failed fails the deploy without a build *)
(* on the app's server. A build server that goes quiet loses its lease,    *)
(* and the prebuild is tried again until its last attempt.                 *)
(*                                                                         *)
(* Every server works one job at a time, and goes to work on other jobs    *)
(* and comes back. A server at work asks for nothing. The app's server is  *)
(* always free again in the end; the others may stay at work for good.     *)
(*                                                                         *)
(* An app's server without the label build hands its builds over: a        *)
(* prebuild is queued while a build server is online, and it waits for it, *)
(* also for one that is only queued; with no build server online it builds *)
(* as it always did, once no server holds the prebuild's lease. Whether    *)
(* the prebuild's servers are at work it does not ask, so its deploys end  *)
(* because they finish their other work.                                   *)
(*                                                                         *)
(* An app's server that carries build is helped only while it is at work:  *)
(* an idle server is given the prebuild then. Free again, it leaves the    *)
(* deploy to a server that holds the prebuild. One that is only queued, or *)
(* whose builder went quiet, also on the last attempt, it closes, and      *)
(* builds the revision itself.                                             *)
(*                                                                         *)
(* Whichever labels the app's server carries, a newer deploy is neither    *)
(* built ahead nor taken until the older one has ended.                    *)
(*                                                                         *)
(* A deployment and its job are two records, written one after the other,  *)
(* and may disagree (Slips): "lost", a deployment whose job was never      *)
(* queued, which nothing ends; "late", a build that ended with its         *)
(* deployment not told: it is queued again, and the report that was only   *)
(* slow may still make the deployment ready while that job waits.          *)
(*                                                                         *)
(* Every server of the team, one taken or removed since among them, can    *)
(* write over what the bucket holds at any time; the app's server takes    *)
(* only what the control plane sealed for the server that built it         *)
(* (decision 0227, bins/agent/src/sealed.rs), and builds it itself         *)
(* otherwise.                                                              *)
(*                                                                         *)
(* Variant "ready" makes the deployment ready when the prebuild is done,   *)
(* before its server has it; "eager" lets an app's server without build    *)
(* claim its job while a prebuild is still to come; "retry" has the app's  *)
(* server build a revision whose prebuild failed; "waits" has one without  *)
(* build wait for the prebuild even when no build server is online;        *)
(* "stale" lets a build server claim the prebuild after the deploy's job   *)
(* was taken; "away" has one without build take its job once every build   *)
(* server is away, though one of them still holds the prebuild;            *)
(* "unchecked" has the app's server run whatever the bucket holds. Of an   *)
(* app's server that carries build: "both" has it build at                 *)
(* once as it comes back, though another holds the prebuild; "queued" has  *)
(* it wait for a prebuild that is only queued, which an idle server may    *)
(* then still take; "newer" has it take the newer deploy while the older   *)
(* one is with its builder. Of either: "overlap" has an older deploy count *)
(* only while its job waits, so the newer one is built ahead while the     *)
(* app's server builds the older; "lost" has one count that no job will    *)
(* end; "over" has a server that hands its builds over hold the job of a   *)
(* deployment that has ended, as if an older one came first; "kept" has an *)
(* older deploy kept ready count no more though a server builds it still.  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    BuildServers, \* the team's other servers that build for others, labelled build
    Carries,      \* whether the app's server may carry build: TRUE, FALSE or either
    Deploys,      \* how many deploys of the app wait: 1 is the oldest
    MaxAttempts,  \* attempts a job makes before it gives up
    MaxFlaps,     \* times a build server goes offline or comes back, at most
    MaxWork,      \* times a server goes to work on another job, at most
    Slips,        \* how a deployment and its job may disagree, one of them once: "lost", "late"
    Variant       \* "safe", or one of the broken ones above

VARIABLES
    carries,   \* whether the app's server carries build
    code,      \* code[d], "good" or "bad": whether the revision builds, wherever it is built
    online,    \* online[b]: build server b called in lately
    flaps,     \* how often a build server went offline or came back
    busy,      \* busy[s]: server s is at work on a job that is none of these
    work,      \* how often a server went to work on such a job
    deploy,    \* deploy[d], the deploy's job: "queued", "leased", "done", "failed", or "lost": never queued
    slip,      \* which of Slips happened, or "none"
    owed,      \* the deploy whose report ended its job and has not reached its deployment yet, or 0
    pre,       \* pre[d], the prebuild job: [state, holder, attempts]; "quiet" gave up as its last builder went quiet
    kept,      \* kept[d], what the bucket holds as the build: "none", the "genuine" one, or a "forged" one
    has,       \* has[d]: the app's server has the build
    compiled,  \* compiled[d]: the app's server built the revision from its source
    note,      \* note[d], why the app's server took its job: "", "alone", "unheld", "notkept" or "taken"
    fooled,    \* the app's server runs what no server built from the revision
    late,      \* a build server claimed a prebuild after the deploy's job had been claimed
    revision   \* revision[d], the deployment: "building", "ready" or "failed"

servers == <<carries, online, flaps, busy, work>>
slipped == <<slip, owed>>
vars == <<servers, slipped, code, deploy, pre, kept, has, compiled, note, fooled, late, revision>>

Nobody == "nobody"
App == "app"
Servers == BuildServers \cup {App}
Ds == 1..Deploys

Elsewhere == \E b \in BuildServers : online[b]
Over(d) == pre[d].state \in {"done", "failed", "quiet"}
Held(d) == pre[d].state = "leased"

\* Whether a server holds the lease of a job, one of these or another.
AtWork(s) ==
    \/ busy[s]
    \/ \E d \in Ds : IF s = App THEN deploy[d] = "leased" ELSE pre[d].holder = s

Ended(d) == revision[d] # "building"

\* Whether a deploy comes before the newer ones: its job will end it, or a server is at work on it still.
Counts(d) ==
    \/ ~Ended(d) /\ (deploy[d] # "lost" \/ Variant = "lost")
    \/ (Held(d) \/ deploy[d] = "leased") /\ Variant # "kept"

\* Whether an older deploy of the app has yet to end: also one a server builds, whose job waits no longer.
OlderFirst(d) == \E o \in Ds : o < d /\ Counts(o) /\ (Variant = "overlap" => deploy[o] = "queued")

\* Whether the job of an older one is still there: the app's server takes them in order.
OlderWaits(d) == \E o \in Ds : o < d /\ deploy[o] \in {"queued", "leased"}

TypeOK ==
    /\ carries \in BOOLEAN
    /\ code \in [Ds -> {"good", "bad"}]
    /\ online \in [BuildServers -> BOOLEAN] /\ flaps \in 0..MaxFlaps
    /\ busy \in [Servers -> BOOLEAN] /\ work \in 0..MaxWork
    /\ deploy \in [Ds -> {"queued", "leased", "done", "failed", "lost"}]
    /\ slip \in {"none"} \cup Slips /\ owed \in 0..Deploys
    /\ pre \in [Ds -> [state : {"none", "queued", "leased", "done", "failed", "quiet", "closed"},
                       holder : BuildServers \cup {Nobody}, attempts : 0..MaxAttempts]]
    /\ kept \in [Ds -> {"none", "genuine", "forged"}]
    /\ has \in [Ds -> BOOLEAN] /\ compiled \in [Ds -> BOOLEAN]
    /\ note \in [Ds -> {"", "alone", "unheld", "notkept", "taken"}]
    /\ fooled \in BOOLEAN /\ late \in BOOLEAN
    /\ revision \in [Ds -> {"building", "ready", "failed"}]

Init ==
    /\ carries \in Carries
    /\ code \in [Ds -> {"good", "bad"}]
    /\ online \in [BuildServers -> BOOLEAN] /\ flaps = 0
    /\ busy \in [Servers -> BOOLEAN] /\ work = 0
    /\ slip \in {"none"} \cup (Slips \cap {"lost"}) /\ owed = 0
    /\ deploy = [d \in Ds |-> IF slip = "lost" /\ d = 1 THEN "lost" ELSE "queued"]
    /\ pre = [d \in Ds |-> [state |-> "none", holder |-> Nobody, attempts |-> 0]]
    /\ kept = [d \in Ds |-> "none"]
    /\ has = [d \in Ds |-> FALSE] /\ compiled = [d \in Ds |-> FALSE]
    /\ note = [d \in Ds |-> ""]
    /\ fooled = FALSE /\ late = FALSE
    /\ revision = [d \in Ds |-> "building"]

\* Whether an app's server that carries build is helped: it is at work.
Helped == AtWork(App) \/ Variant = "queued"

\* The prebuild is queued, once by its key, while the deploy's job waits: for an app's server without build while a
\* build server is online, for one that carries it as an idle server asks for work. No older deploy comes first.
Queue(d) ==
    /\ deploy[d] = "queued" /\ ~Ended(d) /\ pre[d].state = "none" /\ ~OlderFirst(d)
    /\ IF carries THEN Helped /\ \E b \in BuildServers : online[b] /\ ~AtWork(b) ELSE Elsewhere
    /\ pre' = [pre EXCEPT ![d].state = "queued"]
    /\ UNCHANGED <<servers, slipped, code, deploy, kept, has, compiled, note, fooled, late, revision>>

\* An online build server that is not at work claims the prebuild, only while the deploy's job waits.
ClaimPre(b, d) ==
    /\ online[b] /\ ~AtWork(b) /\ pre[d].state = "queued"
    /\ (Variant = "stale" \/ deploy[d] = "queued")
    /\ (Variant = "stale" \/ ~Ended(d)) /\ ~OlderFirst(d) /\ (carries => Helped)
    /\ late' = (late \/ deploy[d] # "queued")
    /\ pre' = [pre EXCEPT ![d] = [state |-> "leased", holder |-> b, attempts |-> @.attempts + 1]]
    /\ UNCHANGED <<servers, slipped, code, deploy, kept, has, compiled, note, fooled, revision>>

\* The build server builds: a good revision is kept in the bucket unless the upload fails, which still ends the
\* prebuild well; a bad one fails, and the build server says why.
FinishPre(b, d) ==
    /\ pre[d].holder = b /\ Held(d) /\ online[b]
    /\ IF code[d] = "good"
          THEN /\ pre' = [pre EXCEPT ![d].state = "done", ![d].holder = Nobody]
               /\ \E k \in {kept[d], "genuine"} : kept' = [kept EXCEPT ![d] = k]
               /\ revision' = IF Variant = "ready" /\ revision[d] = "building"
                                 THEN [revision EXCEPT ![d] = "ready"] ELSE revision
          ELSE /\ pre' = [pre EXCEPT ![d].state = "failed", ![d].holder = Nobody]
               /\ UNCHANGED <<kept, revision>>
    /\ UNCHANGED <<servers, slipped, code, deploy, has, compiled, note, fooled, late>>

\* A build server that went quiet loses its lease: the prebuild is tried again, or gives up after its last attempt.
RunOut(b, d) ==
    /\ pre[d].holder = b /\ Held(d) /\ ~online[b]
    /\ pre' = [pre EXCEPT ![d].state = IF pre[d].attempts >= MaxAttempts THEN "quiet" ELSE "queued",
                          ![d].holder = Nobody]
    /\ UNCHANGED <<servers, slipped, code, deploy, kept, has, compiled, note, fooled, late, revision>>

\* A build server goes offline or comes back.
Flap(b) ==
    /\ flaps < MaxFlaps
    /\ online' = [online EXCEPT ![b] = ~online[b]]
    /\ flaps' = flaps + 1
    /\ UNCHANGED <<carries, busy, work, slipped, code, deploy, pre, kept, has, compiled, note, fooled, late, revision>>

\* A server that is not at work is given another job of the team's, and later is done with it.
GoToWork(s) ==
    /\ work < MaxWork /\ ~AtWork(s)
    /\ busy' = [busy EXCEPT ![s] = TRUE]
    /\ work' = work + 1
    /\ UNCHANGED <<carries, online, flaps, slipped, code, deploy, pre, kept, has, compiled, note, fooled, late, revision>>

ComeBack(s) ==
    /\ busy[s]
    /\ busy' = [busy EXCEPT ![s] = FALSE]
    /\ UNCHANGED <<carries, online, flaps, work, slipped, code, deploy, pre, kept, has, compiled, note, fooled, late, revision>>

\* Another server of the team, or whoever took one, writes something of its own where the build is kept.
Forge(d) ==
    /\ deploy[d] \in {"queued", "leased"} /\ kept[d] # "forged"
    /\ kept' = [kept EXCEPT ![d] = "forged"]
    /\ UNCHANGED <<servers, slipped, code, deploy, pre, has, compiled, note, fooled, late, revision>>

\* When the app's server, free to ask for work, may take the deploy's job.
MayClaim(d) ==
    /\ (~OlderFirst(d) /\ ~OlderWaits(d)) \/ Variant = "newer"
    /\ IF carries
          THEN /\ (~Held(d) \/ Variant = "both")
               /\ (pre[d].state # "queued" \/ Variant # "queued")
          ELSE CASE Variant = "eager" -> TRUE
                 [] Variant = "waits" -> Over(d) \/ (pre[d].state = "none" /\ ~Elsewhere)
                 [] Variant = "away" -> Over(d) \/ ~Elsewhere
                 [] OTHER -> Over(d) \/ (~Elsewhere /\ ~Held(d))

\* The app's server claims its job. One whose prebuild failed is failed then and there, with the prebuild's reason. A
\* prebuild given up because its builders went quiet does the same, unless the app's server carries build: it builds.
ClaimDeploy(d) ==
    /\ deploy[d] = "queued" /\ ~Ended(d) /\ ~AtWork(App) /\ MayClaim(d)
    /\ IF Variant # "retry" /\ (pre[d].state = "failed" \/ (pre[d].state = "quiet" /\ ~carries))
          THEN /\ deploy' = [deploy EXCEPT ![d] = "failed"] /\ revision' = [revision EXCEPT ![d] = "failed"]
               /\ UNCHANGED <<note, pre>>
          ELSE /\ deploy' = [deploy EXCEPT ![d] = "leased"]
               /\ note' = [note EXCEPT ![d] =
                    CASE pre[d].state = "done" /\ kept[d] = "genuine" -> "taken"
                      [] pre[d].state = "done" -> "notkept"
                      [] carries /\ pre[d].state \in {"none", "queued", "quiet", "closed"} -> "unheld"
                      [] ~carries /\ ~Elsewhere -> "alone"
                      [] OTHER -> ""]
               /\ pre' = IF carries /\ pre[d].state = "queued" /\ Variant # "stale"
                            THEN [pre EXCEPT ![d].state = "closed"] ELSE pre
               /\ UNCHANGED revision
    /\ compiled' = [compiled EXCEPT ![d] = FALSE]
    /\ UNCHANGED <<servers, slipped, code, kept, has, fooled, late>>

\* The app's server closes the job of a deployment that has ended, with no work, once no server builds it any more.
Close(d) ==
    /\ deploy[d] = "queued" /\ Ended(d) /\ ~AtWork(App) /\ ~Held(d) /\ ~OlderWaits(d)
    /\ Variant = "over" => (carries \/ ~Elsewhere \/ Over(d))
    /\ deploy' = [deploy EXCEPT ![d] = "done"]
    /\ pre' = [pre EXCEPT ![d].state = IF @ = "queued" THEN "closed" ELSE @]
    /\ UNCHANGED <<servers, slipped, code, kept, has, compiled, note, fooled, late, revision>>

\* What of the bucket the app's server takes.
Takes(d) == kept[d] = "genuine" \/ (Variant = "unchecked" /\ kept[d] = "forged")

\* The app's server works its job: the build from the bucket when it is there, sealed, or built here. Its report ends the
\* job first and then the deployment, which may be late.
FinishDeploy(d) ==
    /\ deploy[d] = "leased"
    /\ fooled' = (fooled \/ (Takes(d) /\ kept[d] = "forged"))
    /\ LET good == Takes(d) \/ code[d] = "good" IN
       /\ compiled' = [compiled EXCEPT ![d] = ~Takes(d)]
       /\ has' = [has EXCEPT ![d] = good]
       /\ deploy' = [deploy EXCEPT ![d] = IF good THEN "done" ELSE "failed"]
       /\ \/ /\ revision' = [revision EXCEPT ![d] = IF @ # "building" THEN @ ELSE IF good THEN "ready" ELSE "failed"]
             /\ UNCHANGED slipped
          \/ /\ good /\ ~Ended(d) /\ slip = "none" /\ "late" \in Slips
             /\ slip' = "late" /\ owed' = d
             /\ UNCHANGED revision
    /\ UNCHANGED <<servers, code, pre, kept, note, late>>

\* The late report reaches the deployment, unless that has ended otherwise meanwhile.
Tell(d) ==
    /\ owed = d /\ owed' = 0
    /\ revision' = [revision EXCEPT ![d] = IF @ = "building" THEN "ready" ELSE @]
    /\ UNCHANGED <<servers, slip, code, deploy, pre, kept, has, compiled, note, fooled, late>>

\* A build that ended with its deployment not told is queued again.
Again(d) ==
    /\ deploy[d] = "done" /\ ~Ended(d)
    /\ deploy' = [deploy EXCEPT ![d] = "queued"]
    /\ UNCHANGED <<servers, slipped, code, pre, kept, has, compiled, note, fooled, late, revision>>

Next ==
    \/ \E d \in Ds : Queue(d) \/ ClaimDeploy(d) \/ FinishDeploy(d) \/ Forge(d)
    \/ \E d \in Ds : Close(d) \/ Tell(d) \/ Again(d)
    \/ \E b \in BuildServers, d \in Ds : ClaimPre(b, d) \/ FinishPre(b, d) \/ RunOut(b, d)
    \/ \E b \in BuildServers : Flap(b)
    \/ \E s \in Servers : GoToWork(s) \/ ComeBack(s)

\* The app's server is free again in the end. Of the others that is asked only when it does not carry build: it waits
\* for a prebuild that is queued for servers at work, as they finish what they hold.
Fairness ==
    /\ \A d \in Ds : WF_vars(Queue(d)) /\ WF_vars(ClaimDeploy(d)) /\ WF_vars(FinishDeploy(d))
    /\ \A d \in Ds : WF_vars(Close(d)) /\ WF_vars(Again(d))
    /\ \A b \in BuildServers, d \in Ds : WF_vars(ClaimPre(b, d)) /\ WF_vars(FinishPre(b, d)) /\ WF_vars(RunOut(b, d))
    /\ WF_vars(ComeBack(App))
    /\ \A b \in BuildServers : WF_vars(~carries /\ ComeBack(b))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* A deployment is ready only once the server that runs it has its build.
ReadyMeansTaken == \A d \in Ds : revision[d] = "ready" => has[d]

\* The app's server runs the build a server made of the revision, whatever else was put where it is kept.
RunsOnlyWhatWasBuilt == ~fooled

\* The app's server builds from source only when no build server was online as it took its job, or the bucket
\* did not get the build server's, or no longer holds it: never beside a build server's build, nor again after one
\* failed. One that carries build also does when nobody held a prebuild as it took its job.
CompilesOnlyWhenItMust ==
    \A d \in Ds : compiled[d] => \/ note[d] \in {"alone", "notkept"} \/ kept[d] = "forged"
                                 \/ carries /\ note[d] = "unheld"

\* A build server never builds a revision whose server has already taken its job.
PrebuildsOnlyWhileWaiting == ~late

\* The app's server never works a deploy while another server holds its prebuild, whichever labels it carries.
NeverBoth == \A d \in Ds : ~(deploy[d] = "leased" /\ Held(d))

\* Two deploys of one app are never at work at once, on whichever servers.
OneDeployAtATime ==
    \A d, e \in Ds : (deploy[d] = "leased" \/ Held(d)) /\ (deploy[e] = "leased" \/ Held(e)) => d = e

\* Every deploy that has a job ends, ready or failed, whatever its build servers do.
EventuallyEnds == \A d \in Ds : <>(Ended(d) \/ deploy[d] = "lost")
=============================================================================
