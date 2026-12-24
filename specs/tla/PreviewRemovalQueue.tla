------------------------ MODULE PreviewRemovalQueue ------------------------
(***************************************************************************)
(* What becomes of a build that waits when the deployment it is of is      *)
(* removed (decision 0258; crates/application/src/builds_unbuilt.rs, and   *)
(* `settle` in prebuilds.rs). `PreviewRemoval` says what a removal is.     *)
(*                                                                         *)
(* One deployment and one job of it: a deploy's own build, or the build    *)
(* of a ready one again on a server that lacks it. As the team's servers   *)
(* ask for work, control planes look at the jobs that wait, read which     *)
(* deployments were removed, and either end the job with nothing built or  *)
(* hand it out. The job is kept by the queue and the deployment by         *)
(* another store, so ending both is two steps. A person may remove the     *)
(* deployment, production be pointed at it or let go of it, a server go    *)
(* quiet, and one control plane stop, between any two steps.               *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "trusting": a job is handed out on what was read before it was claimed, *)
(*   and its deployment is not looked at again.                            *)
(* "as-failed": the job is ended as failed, so whoever carries on what a   *)
(*   control plane that stopped left undone says that the deploy failed.   *)
(* "alias-first": what production keeps is read before what was removed.   *)
(***************************************************************************)
CONSTANTS Planes, Flaw

VARIABLES
    removed,    \* the deployment is removed
    kept,       \* production serves it, or can be rolled back to it
    status,     \* the deployment's: "building", "ready", "failed" or "skipped"
    deploy,     \* its deploy's job: "waits", "claimed" (not handed out yet), "built" (a server builds it), "closed"
                \* (ended, its deployment not yet) or "over"
    again,      \* the job that builds it again: "none", "waits", "built" or "closed" (with nothing built)
    doing,      \* doing[p]: what a control plane does, and what it read
    stopped     \* a control plane has stopped, which one does once

vars == <<removed, kept, status, deploy, again, doing, stopped>>

Doing(what, gone, keeps) == [does |-> what, gone |-> gone, keeps |-> keeps]
Idle == Doing("idle", FALSE, FALSE)
Set(p, what) == doing' = [doing EXCEPT ![p] = what]

Init ==
    /\ removed = FALSE /\ kept = FALSE /\ stopped = FALSE
    /\ doing = [p \in Planes |-> Idle]
    /\ \/ status = "building" /\ deploy = "waits" /\ again = "none"
       \/ status = "ready" /\ deploy = "over" /\ again = "waits"

-----------------------------------------------------------------------------
\* What happens to the deployment meanwhile.

Remove == ~removed /\ removed' = TRUE /\ UNCHANGED <<kept, status, deploy, again, doing, stopped>>

\* Production is never pointed at one that is gone (`GoneForGood` of `PreviewRemoval`).
Promote ==
    /\ status = "ready" /\ ~kept /\ ~removed
    /\ kept' = TRUE
    /\ UNCHANGED <<removed, status, deploy, again, doing, stopped>>

LetsGo == kept /\ kept' = FALSE /\ UNCHANGED <<removed, status, deploy, again, doing, stopped>>

-----------------------------------------------------------------------------
\* A server asks for work.

\* It reads what was removed, and after that what production keeps.
Reads(p) ==
    /\ doing[p] = Idle
    /\ deploy = "waits" \/ again = "waits"
    /\ IF Flaw = "alias-first" THEN Set(p, Doing("reads", FALSE, kept)) ELSE Set(p, Doing("reads", removed, FALSE))
    /\ UNCHANGED <<removed, kept, status, deploy, again, stopped>>

ReadsOn(p) ==
    /\ doing[p].does = "reads"
    /\ IF Flaw = "alias-first"
       THEN Set(p, Doing("judges", removed, doing[p].keeps))
       ELSE Set(p, Doing("judges", doing[p].gone, kept))
    /\ UNCHANGED <<removed, kept, status, deploy, again, stopped>>

Ended == IF status = "building" THEN "skipped" ELSE status

\* A deploy that waits for a deployment that was removed ends here. Another server may have taken it since.
JudgesDeploy(p) ==
    /\ doing[p].does = "judges" /\ again = "none"
    /\ IF deploy # "waits" THEN Set(p, Idle) /\ UNCHANGED deploy
       ELSE IF doing[p].gone THEN deploy' = "closed" /\ Set(p, Doing("ends", TRUE, FALSE))
       ELSE deploy' = "claimed" /\ Set(p, Doing("settles", FALSE, FALSE))
    /\ UNCHANGED <<removed, kept, status, again, stopped>>

\* The job claimed, the deployment is read again before it is handed out.
Settles(p) ==
    /\ doing[p].does = "settles"
    /\ IF status # "building" \/ (removed /\ Flaw # "trusting")
       THEN deploy' = "closed" /\ Set(p, Doing("ends", TRUE, FALSE))
       ELSE deploy' = "built" /\ Set(p, Idle)
    /\ UNCHANGED <<removed, kept, status, again, stopped>>

\* The deployment ends with its job. One a prebuild failed since stays so.
Ends(p) ==
    /\ doing[p].does = "ends"
    /\ status' = Ended
    /\ deploy' = "over"
    /\ Set(p, Idle)
    /\ UNCHANGED <<removed, kept, again, stopped>>

\* The queue hands out a job that ended with nobody told, its control plane gone. Another ends the deployment, by what
\* the queue says of the job; one that was not removed is built again, its server's report being lost.
CarriesOn(p) ==
    /\ doing[p] = Idle
    /\ deploy = "closed" /\ \A q \in Planes : doing[q].does # "ends"
    /\ IF ~removed /\ status = "building"
       THEN deploy' = "waits" /\ UNCHANGED status
       ELSE /\ deploy' = "over"
            /\ status' = IF Flaw = "as-failed" /\ status = "building" THEN "failed" ELSE Ended
    /\ UNCHANGED <<removed, kept, again, doing, stopped>>

\* A build again is for production as much as for the preview.
JudgesAgain(p) ==
    /\ doing[p].does = "judges" /\ again # "none"
    /\ again' = IF again # "waits" THEN again ELSE IF doing[p].gone /\ ~doing[p].keeps THEN "closed" ELSE "built"
    /\ Set(p, Idle)
    /\ UNCHANGED <<removed, kept, status, deploy, stopped>>

-----------------------------------------------------------------------------
\* Builds, on servers.

\* A report is taken for a deployment that is still building: a build finishes once.
Reports ==
    /\ deploy = "built" /\ status = "building"
    /\ deploy' = "over"
    /\ status' \in {"ready", "failed"}
    /\ UNCHANGED <<removed, kept, again, doing, stopped>>

\* The queue has its report, and the control plane stops before the deployment does.
ReportLost ==
    /\ deploy = "built" /\ ~stopped
    /\ deploy' = "closed" /\ stopped' = TRUE
    /\ UNCHANGED <<removed, kept, status, again, doing>>

\* The server went quiet, or the control plane that claimed the job for it stopped: its lease runs out.
LeaseRunsOut ==
    /\ deploy = "built" \/ (deploy = "claimed" /\ \A p \in Planes : doing[p].does # "settles")
    /\ deploy' = "waits"
    /\ UNCHANGED <<removed, kept, status, again, doing, stopped>>

\* It is built ahead on another server meanwhile (decision 0094), which fails: that ends the deployment then and there.
AheadFails ==
    /\ deploy = "waits" /\ status = "building"
    /\ status' = "failed"
    /\ UNCHANGED <<removed, kept, deploy, again, doing, stopped>>

Stop(p) ==
    /\ ~stopped /\ stopped' = TRUE
    /\ doing[p] # Idle
    /\ Set(p, Idle)
    /\ UNCHANGED <<removed, kept, status, deploy, again>>

GoesOn(p) ==
    \/ ReadsOn(p) \/ JudgesDeploy(p) \/ Settles(p) \/ Ends(p) \/ JudgesAgain(p)

Next ==
    \/ Remove \/ Promote \/ LetsGo \/ Reports \/ ReportLost \/ LeaseRunsOut \/ AheadFails
    \/ \E p \in Planes : Reads(p) \/ GoesOn(p) \/ CarriesOn(p) \/ Stop(p)

\* Servers go on asking, and a build ends or its lease does.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes : WF_vars(GoesOn(p))
    /\ WF_vars(\E p \in Planes : Reads(p)) /\ WF_vars(\E p \in Planes : CarriesOn(p))
    /\ WF_vars(Reports \/ LeaseRunsOut)

-----------------------------------------------------------------------------
TypeOK ==
    /\ removed \in BOOLEAN /\ kept \in BOOLEAN /\ stopped \in BOOLEAN
    /\ status \in {"building", "ready", "failed", "skipped"}
    /\ deploy \in {"waits", "claimed", "built", "closed", "over"}
    /\ again \in {"none", "waits", "built", "closed"}

\* No server begins to build a deployment that was removed.
RemovedIsNotBuilt == [][deploy # "built" /\ deploy' = "built" => ~removed]_vars

\* A build that is under way runs to its end: its deployment waits for what its server reports.
RunsToItsEnd == deploy = "built" => status = "building"

\* A deployment ended with nothing built is never said to have failed, and one that is ready stays ready.
EndsAsItIs ==
    /\ [][status' = "failed" /\ status # "failed" => deploy \in {"built", "waits"}]_vars
    /\ [][status = "ready" => status' = "ready"]_vars

\* What production serves or can be rolled back to is built again, removed or not.
KeptIsBuilt == again = "closed" => removed /\ ~kept

\* What was removed leaves the queue, and its deployment does not stay building.
RemovedEnds == removed ~> (status # "building" /\ deploy = "over")
GoneLeavesTheQueue == (removed /\ ~kept) ~> again # "waits"
=============================================================================
