-------------------------- MODULE AppsWhileBuilding --------------------------
(***************************************************************************)
(* A server's apps while a build job runs there (decision 0043): the job   *)
(* starts a revision's processes before any routing table names them,      *)
(* reports, and reads the table again. The loop that keeps house (starting *)
(* again what crashed, stopping what no table routes) goes on meanwhile,   *)
(* and so must spare the revision being built. A job may take as long as a *)
(* build may, so nothing is owed by its end.                               *)
(*                                                                         *)
(* One app, whose production is "old". A deploy builds "new", and at any   *)
(* moment someone rolls back to "back", whose build this server has        *)
(* removed: another job builds it again (decision 0036). Until then the    *)
(* table on disk, which the router serves by, keeps the revision it had.   *)
(*                                                                         *)
(* Mode "spared": keeping house reads which revision is being built, then  *)
(* the table on disk; the job says it is done with the revision only once  *)
(* the table read after its report is on disk; and a table is written with *)
(* a revision whose build is here and whose job has ended. The naive       *)
(* versions: "busy" keeps no house while a job runs (the previous          *)
(* version), "unspared" spares nothing, "table-first" reads the table      *)
(* before what is being built, "early" says the job is done before it      *)
(* reads the table again, "as-told" writes whatever the control plane      *)
(* routes, and "too-soon" takes a build for here while its job still runs. *)
(***************************************************************************)
CONSTANT Mode

VARIABLES
    routed,     \* the revision the control plane routes to
    disk,       \* the revision the table on this server's disk routes to
    builds,     \* the revisions whose build is here
    runs,       \* each revision's processes: "none" (not started yet), "running", "crashed", "stopped"
    job,        \* the job: "none", "building", "built", "launched", "reported", "read" (or "said", mode "early")
    makes,      \* the revision the job, or the last one, makes
    building,   \* that revision is marked as being built
    house,      \* the house-keeping: "idle", "half" (it has read one of the two), "acts"
    spares,     \* the revision it read as being built, or "none"
    saw         \* the revision it read the table as routing to

vars == <<routed, disk, builds, runs, job, makes, building, house, spares, saw>>

Revisions == {"old", "new", "back"}

TypeOK ==
    /\ routed \in Revisions /\ disk \in Revisions /\ saw \in Revisions /\ makes \in Revisions
    /\ builds \subseteq Revisions
    /\ runs \in [Revisions -> {"none", "running", "crashed", "stopped"}]
    /\ job \in {"none", "building", "built", "launched", "reported", "read", "said"}
    /\ building \in BOOLEAN /\ spares \in Revisions \cup {"none"}
    /\ house \in {"idle", "half", "acts"}

Init ==
    /\ routed = "old" /\ disk = "old" /\ saw = "old" /\ builds = {"old"}
    /\ runs = [r \in Revisions |-> IF r = "old" THEN "running" ELSE "none"]
    /\ job = "none" /\ makes = "old" /\ building = FALSE
    /\ house = "idle" /\ spares = "none"

Rollback ==
    /\ routed # "back"
    /\ routed' = "back"
    /\ UNCHANGED <<disk, builds, runs, job, makes, building, house, spares, saw>>

(* One job at a time: the deploy's, or the build again of what is routed and not here. *)
Claim(r) ==
    /\ job = "none"
    /\ r \notin builds
    /\ r = "new" \/ (r = "back" /\ routed = "back")
    /\ job' = "building" /\ makes' = r
    /\ building' = (Mode # "unspared")
    /\ UNCHANGED <<routed, disk, builds, runs, house, spares, saw>>

(* The build is whole on the disk before anything of it runs. *)
Build ==
    /\ job = "building"
    /\ job' = "built"
    /\ builds' = builds \cup {makes}
    /\ UNCHANGED <<routed, disk, runs, makes, building, house, spares, saw>>

(* Starting processes and keeping house take turns (one lock), so none starts while the other is half way. *)
Launch ==
    /\ job = "built"
    /\ house = "idle"
    /\ job' = "launched"
    /\ runs' = [runs EXCEPT ![makes] = "running"]
    /\ UNCHANGED <<routed, disk, builds, makes, building, house, spares, saw>>

(* A deploy goes live as it is reported, unless production was rolled back meanwhile (decision 0040). *)
Report ==
    /\ job = "launched"
    /\ job' = "reported"
    /\ routed' = IF routed = "old" THEN makes ELSE routed
    /\ UNCHANGED <<disk, builds, runs, makes, building, house, spares, saw>>

(* What a table read now is written as. *)
Served(working) ==
    IF \/ Mode = "as-told"
       \/ routed \in builds /\ ~(working /\ building /\ routed = makes /\ Mode # "too-soon")
    THEN routed ELSE disk

(* The table read while a job runs, and the one each turn starts with. *)
Read ==
    /\ job \in {"none", "building", "built", "launched"}
    /\ disk # Served(job # "none")
    /\ disk' = Served(job # "none")
    /\ UNCHANGED <<routed, builds, runs, job, makes, building, house, spares, saw>>

ReadAfter ==
    /\ job = IF Mode = "early" THEN "said" ELSE "reported"
    /\ disk' = Served(FALSE)
    /\ job' = IF Mode = "early" THEN "none" ELSE "read"
    /\ UNCHANGED <<routed, builds, runs, makes, building, house, spares, saw>>

SayDone ==
    /\ job = IF Mode = "early" THEN "reported" ELSE "read"
    /\ building' = FALSE
    /\ job' = IF Mode = "early" THEN "said" ELSE "none"
    /\ UNCHANGED <<routed, disk, builds, runs, makes, house, spares, saw>>

(* What the house-keeping reads, one thing at a time: the job goes on between the two. *)
ReadBuilding == spares' = (IF building THEN makes ELSE "none") /\ UNCHANGED saw
ReadTable == saw' = disk /\ UNCHANGED spares

Look ==
    /\ house = "idle"
    /\ Mode # "busy" \/ job = "none"
    /\ house' = "half"
    /\ IF Mode = "table-first" THEN ReadTable ELSE ReadBuilding
    /\ UNCHANGED <<routed, disk, builds, runs, job, makes, building>>

LookAgain ==
    /\ house = "half"
    /\ house' = "acts"
    /\ IF Mode = "table-first" THEN ReadBuilding ELSE ReadTable
    /\ UNCHANGED <<routed, disk, builds, runs, job, makes, building>>

(* What is routed runs where its build is here, what is being built is left as it is, and nothing else runs. *)
KeepHouse ==
    /\ house = "acts"
    /\ house' = "idle"
    /\ runs' = [r \in Revisions |->
                    IF r = spares THEN runs[r]
                    ELSE IF r = saw /\ r \in builds THEN "running"
                    ELSE IF runs[r] = "none" THEN "none" ELSE "stopped"]
    /\ UNCHANGED <<routed, disk, builds, job, makes, building, spares, saw>>

Crash(r) ==
    /\ runs[r] = "running"
    /\ runs' = [runs EXCEPT ![r] = "crashed"]
    /\ UNCHANGED <<routed, disk, builds, job, makes, building, house, spares, saw>>

Next ==
    \/ Rollback \/ Build \/ Launch \/ Report \/ Read \/ ReadAfter \/ SayDone
    \/ Look \/ LookAgain \/ KeepHouse
    \/ \E r \in Revisions : Claim(r) \/ Crash(r)

(* Fair to the house-keeping and to reading the table: a job may go on for as long as it likes, but what follows its *)
(* report is a call or two. *)
Fairness ==
    /\ WF_vars(Look) /\ WF_vars(LookAgain) /\ WF_vars(KeepHouse)
    /\ WF_vars(Read) /\ WF_vars(ReadAfter) /\ WF_vars(SayDone)

Spec == Init /\ [][Next]_vars /\ Fairness

(* The router is never sent to a revision with no build here: visitors keep what they had until there is one. *)
ServedIsHere == disk \in builds

(* Nor to one whose processes were never started, or were stopped for want of a table that names them. *)
ServedIsUp == runs[disk] \in {"running", "crashed"}

(* What serves is started again when it crashes, however long a build takes. *)
CrashedComesBack == \A r \in Revisions : (runs[r] = "crashed" /\ disk = r) ~> (runs[r] # "crashed" \/ disk # r)

(* A rollback to a build that is here reaches the router, however long the job that runs takes. *)
RoutedIsServed ==
    \A r \in Revisions :
        (routed = r /\ r \in builds /\ ~(building /\ makes = r)) ~> (disk = r \/ routed # r)
=============================================================================
