---------------------------- MODULE ReleaseRuns ----------------------------
(***************************************************************************)
(* Runs of the Release workflow (.github/workflows/release.yml), started   *)
(* by people and scripts at any time, for the same version or another, as  *)
(* a release or as a rehearsal.                                            *)
(*                                                                         *)
(* GitHub runs one of a concurrency group at a time. A run that finds      *)
(* another in its group waits, and takes the place of one that waited      *)
(* before it. A run asks first whether its version is out, then builds,    *)
(* then publishes, then adds the Mac's CLI and the npm package, and may    *)
(* fail at each. One run's failed jobs are run again: in the same group,   *)
(* and without asking again, since that job passed.                        *)
(*                                                                         *)
(* Mode "right" is the workflow: a group for each version, and one of its  *)
(* own for each rehearsal. The others: "none" has no group, as it was;     *)
(* "cancels" ends the run that is going; "wide" has one group for every    *)
(* version; "rehearsals" has a version's rehearsals in its group.          *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Runs,       \* how many runs are started at most
    Versions,   \* how many versions there are
    Mode

VARIABLES
    version,    \* of each run: the version it is for, 0 before it is started
    rehearsal,  \* the runs that rehearse
    run,        \* of each run: where it is
    again,      \* the run whose failed jobs were run again, if any
    tag         \* of each version: the run that published it, or 0

vars == <<version, rehearsal, run, again, tag>>

AllRuns == 1..Runs
AllVersions == 1..Versions
UnderWay == {"asks", "builds", "publishes", "adds"}
Over == {"done", "refused", "failed", "replaced", "cancelled"}

TypeOK ==
    /\ version \in [AllRuns -> 0..Versions]
    /\ rehearsal \subseteq AllRuns
    /\ run \in [AllRuns -> {"no", "waits"} \cup UnderWay \cup Over]
    /\ again \subseteq AllRuns
    /\ tag \in [AllVersions -> 0..Runs]

Init ==
    /\ version = [r \in AllRuns |-> 0]
    /\ rehearsal = {}
    /\ run = [r \in AllRuns |-> "no"]
    /\ again = {}
    /\ tag = [v \in AllVersions |-> 0]

(* release.yml's `concurrency.group`, for a run of version v that rehearses or not. *)
Group(r, v, rehearses) ==
    CASE Mode = "none" -> <<"run", r>>
      [] Mode = "rehearsals" -> <<"release", v>>
      [] rehearses -> <<"run", r>>
      [] Mode = "wide" -> <<"release", 0>>
      [] OTHER -> <<"release", v>>

GroupOf(r) == Group(r, version[r], r \in rehearsal)

(* Where a run goes on: at the question whether its version is out, or, run again, at the jobs that failed. *)
First(r, isAgain) ==
    IF ~isAgain THEN "asks"
    ELSE IF version[r] # 0 /\ tag[version[r]] = r THEN "adds"
    ELSE "builds"

(* What GitHub does with a run that enters group g. *)
Enter(r, g, isAgain) ==
    LET going == {o \in AllRuns \ {r}: run[o] \in UnderWay /\ GroupOf(o) = g}
        waiting == {o \in AllRuns \ {r}: run[o] = "waits" /\ GroupOf(o) = g}
        stays == going \cup waiting # {} /\ Mode # "cancels"
    IN run' = [o \in AllRuns |->
        IF o = r THEN (IF stays THEN "waits" ELSE First(r, isAgain))
        ELSE IF o \in waiting THEN "replaced"
        ELSE IF o \in going /\ Mode = "cancels" THEN "cancelled"
        ELSE run[o]]

(* Runs are numbered as they are started, and versions as they are first asked for. *)
Start(r) ==
    /\ run[r] = "no"
    /\ \A o \in 1..(r - 1): run[o] # "no"
    /\ \E v \in AllVersions, rehearses \in BOOLEAN:
        /\ v = 1 \/ \E o \in AllRuns: version[o] = v - 1
        /\ version' = [version EXCEPT ![r] = v]
        /\ rehearsal' = IF rehearses THEN rehearsal \cup {r} ELSE rehearsal
        /\ Enter(r, Group(r, v, rehearses), FALSE)
    /\ UNCHANGED <<again, tag>>

RunAgain(r) ==
    /\ run[r] = "failed"
    /\ again = {}
    /\ again' = again \cup {r}
    /\ Enter(r, GroupOf(r), TRUE)
    /\ UNCHANGED <<version, rehearsal, tag>>

Begin(r) ==
    /\ run[r] = "waits"
    /\ \A o \in AllRuns \ {r}: ~(run[o] \in UnderWay /\ GroupOf(o) = GroupOf(r))
    /\ run' = [run EXCEPT ![r] = First(r, r \in again)]
    /\ UNCHANGED <<version, rehearsal, again, tag>>

(* The job `check`. *)
Ask(r) ==
    /\ run[r] = "asks"
    /\ run' = [run EXCEPT ![r] =
        IF r \notin rehearsal /\ tag[version[r]] # 0 THEN "refused" ELSE "builds"]
    /\ UNCHANGED <<version, rehearsal, again, tag>>

Build(r) ==
    /\ run[r] = "builds"
    /\ run' = [run EXCEPT ![r] = "publishes"]
    /\ UNCHANGED <<version, rehearsal, again, tag>>

(* `gh release create` refuses a version that is out. *)
Publish(r) ==
    /\ run[r] = "publishes"
    /\ IF r \in rehearsal THEN
            /\ run' = [run EXCEPT ![r] = "adds"]
            /\ tag' = tag
       ELSE IF tag[version[r]] # 0 THEN
            /\ run' = [run EXCEPT ![r] = "failed"]
            /\ tag' = tag
       ELSE
            /\ run' = [run EXCEPT ![r] = "adds"]
            /\ tag' = [tag EXCEPT ![version[r]] = r]
    /\ UNCHANGED <<version, rehearsal, again>>

Add(r) ==
    /\ run[r] = "adds"
    /\ run' = [run EXCEPT ![r] = "done"]
    /\ UNCHANGED <<version, rehearsal, again, tag>>

Fail(r) ==
    /\ run[r] \in UnderWay
    /\ run' = [run EXCEPT ![r] = "failed"]
    /\ UNCHANGED <<version, rehearsal, again, tag>>

Goes(r) == Begin(r) \/ Ask(r) \/ Build(r) \/ Publish(r) \/ Add(r)

Next == \E r \in AllRuns: Start(r) \/ RunAgain(r) \/ Fail(r) \/ Goes(r)

(* A run may be started, fail or be run again, or not. What was started ends. *)
Spec == Init /\ [][Next]_vars /\ \A r \in AllRuns: WF_vars(Goes(r))

Releases(r, v) == version[r] = v /\ r \notin rehearsal

(* What must never happen: two runs making one version at once; a run building what is out, unless a person ran its     *)
(* failed jobs again; a run ended by another once it is going; and a run waiting for one of another version, or for or  *)
(* as a rehearsal.                                                                                                      *)
OneAtATime ==
    \A r, o \in AllRuns: \A v \in AllVersions:
        r # o /\ Releases(r, v) /\ Releases(o, v) => ~(run[r] \in UnderWay /\ run[o] \in UnderWay)
BuildsNothingThatIsOut ==
    \A r \in AllRuns \ (rehearsal \cup again): run[r] = "builds" => tag[version[r]] = 0
NoneIsEnded == \A r \in AllRuns: run[r] # "cancelled"
WaitsForItsOwnVersion ==
    \A r, o \in AllRuns:
        r # o /\ run[r] = "waits" /\ run[o] \in UnderWay /\ GroupOf(r) = GroupOf(o) =>
            version[r] = version[o] /\ r \notin rehearsal /\ o \notin rehearsal

(* What must happen in the end: every run is over, and a version somebody released is out, unless every run for it that *)
(* went failed. So one that waited for a run that failed goes on.                                                       *)
Ends == \A r \in AllRuns: run[r] = "waits" ~> run[r] # "waits"
OutUnlessAllFailed ==
    <>[](\A v \in AllVersions:
        \/ tag[v] # 0
        \/ \A r \in AllRuns: Releases(r, v) => run[r] \in {"failed", "replaced"})
=============================================================================
