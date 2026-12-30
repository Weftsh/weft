------------------------------ MODULE DiskFloor ------------------------------
(***************************************************************************)
(* The floor of free disk an agent keeps (decision 0185;                   *)
(* bins/agent/src/disk_floor.rs): an app that writes while its server's    *)
(* disk is under the floor is stopped, and stays stopped.                  *)
(*                                                                         *)
(* Four things act on one app's processes at once: the floor's thread,     *)
(* which stops an app that writes; the agent's turn, which starts what the *)
(* routing table routes and is not running, stops what it no longer       *)
(* routes and forgets what it knew of revisions gone from it; the router,  *)
(* which freezes an idle app and wakes it at the next visit; and the agent *)
(* restarting, which keeps only what it wrote down. An app runs two        *)
(* replicas, either of which may crash. A deploy moves the route to a new   *)
(* revision once.                                                          *)
(*                                                                         *)
(* Mode "careful": the floor writes the app down as stopped (in memory and *)
(* on disk) and stops its processes in one step, under the lock the turn,  *)
(* a freeze and a wake take; the turn starts nothing written down; a       *)
(* freeze of a stopped app does nothing and a wake of one fails. "late":   *)
(* the floor stops the processes, then writes the app down. "unlocked":    *)
(* the turn reads what is written down, then starts what it read was not,  *)
(* a step later. "wakeful": a freeze and a wake take no notice of it.      *)
(* "forgetful": the floor keeps it in memory alone.                        *)
(*                                                                         *)
(* Beside the app runs one service, a database (decision 2078;             *)
(* bins/agent/src/services/filling.rs). The floor writes it down as        *)
(* stopped in its folder, and it is stopped after that, which may take a   *)
(* minute; its own thread, once the agent was told what to run, starts it  *)
(* where nothing is written down and the disk is not under the floor, and  *)
(* forgets what is written once it has stopped and the disk is above twice *)
(* the floor. "eager": it starts what the floor stopped at its next look,  *)
(* as it does any that ended.                                              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    R1,
    R2,
    NoRev,
    Replicas,
    Mode

Revs == {R1, R2}

VARIABLES
    routed,     \* the revision the routing table routes
    running,    \* running[r]: how many of r's replicas run
    frozen,     \* frozen[r]: the agent's record that r is frozen (kept on disk)
    stopped,    \* stopped[r]: the agent's record, in memory, that the floor stopped r
    saved,      \* saved[r]: that record on disk
    held,       \* held[r]: the floor stopped r (what the agent ought to know)
    half,       \* "late": the revision whose processes the floor stopped and has not yet written down, or NoRev
    read,       \* "unlocked": the revision the turn read it may start, or NoRev
    restarts,   \* how often the agent has restarted
    disk,       \* "short": under the floor, "near": under twice the floor, "clear": above that
    svc,        \* whether the service's container runs
    kept,       \* the record in the service's folder that the floor stopped it
    barred,     \* the floor stopped the service, and the disk was not clear since (what the agent ought to know)
    told        \* whether the agent was told, since it started, what services to run

service == <<disk, svc, kept, barred, told>>

vars == <<routed, running, frozen, stopped, saved, held, half, read, restarts, service>>

TypeOK ==
    /\ routed \in Revs
    /\ running \in [Revs -> 0..Replicas]
    /\ frozen \in [Revs -> BOOLEAN]
    /\ stopped \in [Revs -> BOOLEAN]
    /\ saved \in [Revs -> BOOLEAN]
    /\ held \in [Revs -> BOOLEAN]
    /\ half \in Revs \cup {NoRev}
    /\ read \in Revs \cup {NoRev}
    /\ restarts \in 0..1
    /\ disk \in {"short", "near", "clear"}
    /\ svc \in BOOLEAN
    /\ kept \in BOOLEAN
    /\ barred \in BOOLEAN
    /\ told \in BOOLEAN

Init ==
    /\ routed = R1
    /\ running = [r \in Revs |-> 0]
    /\ frozen = [r \in Revs |-> FALSE]
    /\ stopped = [r \in Revs |-> FALSE]
    /\ saved = [r \in Revs |-> FALSE]
    /\ held = [r \in Revs |-> FALSE]
    /\ half = NoRev
    /\ read = NoRev
    /\ restarts = 0
    /\ disk = "clear"
    /\ svc = FALSE
    /\ kept = FALSE
    /\ barred = FALSE
    /\ told = FALSE

\* The disk is under the floor and r is writing: the floor stops it.
Floor(r) ==
    /\ disk = "short"
    /\ running[r] > 0
    /\ half = NoRev
    /\ held' = [held EXCEPT ![r] = TRUE]
    /\ running' = [running EXCEPT ![r] = 0]
    /\ IF Mode = "late"
       THEN /\ half' = r
            /\ UNCHANGED <<stopped, saved>>
       ELSE /\ stopped' = [stopped EXCEPT ![r] = TRUE]
            /\ saved' = IF Mode = "forgetful" THEN saved ELSE [saved EXCEPT ![r] = TRUE]
            /\ UNCHANGED half
    /\ UNCHANGED <<routed, frozen, read, restarts, service>>

\* "late": the floor writes down what it stopped.
FloorWrites ==
    /\ half /= NoRev
    /\ stopped' = [stopped EXCEPT ![half] = TRUE]
    /\ saved' = [saved EXCEPT ![half] = TRUE]
    /\ half' = NoRev
    /\ UNCHANGED <<routed, running, frozen, held, read, restarts, service>>

\* What the turn forgets and stops: everything of a revision the table no longer routes.
Kept(f) == [r \in Revs |-> f[r] /\ r = routed]

KeptRunning == [r \in Revs |-> IF r = routed THEN running[r] ELSE 0]

MayStart(r) == r = routed /\ running[r] < Replicas /\ ~frozen[r] /\ ~stopped[r]

\* The agent's turn, whole ("careful", "late", "wakeful", "forgetful"), or its read ("unlocked").
Turn ==
    /\ read = NoRev
    /\ stopped' = Kept(stopped)
    /\ saved' = Kept(saved)
    /\ frozen' = Kept(frozen)
    /\ IF Mode = "unlocked"
       THEN /\ read' = IF MayStart(routed) THEN routed ELSE NoRev
            /\ running' = KeptRunning
       ELSE /\ running' = [r \in Revs |-> IF MayStart(r) THEN Replicas ELSE KeptRunning[r]]
            /\ UNCHANGED read
    /\ UNCHANGED <<routed, held, half, restarts, service>>

\* "unlocked": the turn starts what it read it may start.
TurnStarts ==
    /\ read /= NoRev
    /\ running' = [running EXCEPT ![read] = IF read = routed THEN Replicas ELSE @]
    /\ read' = NoRev
    /\ UNCHANGED <<routed, frozen, stopped, saved, held, half, restarts, service>>

\* The router freezes an idle app: the agent writes it down as frozen, then stops it.
Freeze(r) ==
    /\ r = routed
    /\ ~frozen[r]
    /\ IF stopped[r] /\ Mode /= "wakeful"
       THEN UNCHANGED <<frozen, running>>
       ELSE /\ frozen' = [frozen EXCEPT ![r] = TRUE]
            /\ running' = [running EXCEPT ![r] = 0]
    /\ UNCHANGED <<routed, stopped, saved, held, half, read, restarts, service>>

\* A visit wakes a frozen app: the agent starts it, then clears the record.
Wake(r) ==
    /\ r = routed
    /\ frozen[r]
    /\ IF stopped[r] /\ Mode /= "wakeful"
       THEN UNCHANGED <<frozen, running>>
       ELSE /\ frozen' = [frozen EXCEPT ![r] = FALSE]
            /\ running' = [running EXCEPT ![r] = Replicas]
    /\ UNCHANGED <<routed, stopped, saved, held, half, read, restarts, service>>

\* One of r's replicas exits.
Crash(r) ==
    /\ running[r] > 0
    /\ running' = [running EXCEPT ![r] = @ - 1]
    /\ UNCHANGED <<routed, frozen, stopped, saved, held, half, read, restarts, service>>

\* The agent restarts: it keeps what it wrote to disk, and the apps' containers keep running.
Restart ==
    /\ restarts = 0
    /\ restarts' = 1
    /\ stopped' = saved
    /\ half' = NoRev
    /\ read' = NoRev
    /\ told' = FALSE
    /\ UNCHANGED <<routed, running, frozen, saved, held, disk, svc, kept, barred>>

Deploy ==
    /\ routed = R1
    /\ routed' = R2
    /\ UNCHANGED <<running, frozen, stopped, saved, held, half, read, restarts, service>>

app == <<routed, running, frozen, stopped, saved, held, half, read, restarts>>

\* What is written on the disk and removed from it, by whatever is on the server, moves it by one level.
DiskMoves ==
    /\ disk' \in IF disk = "near" THEN {"short", "clear"} ELSE {"near"}
    /\ barred' = (barred /\ disk' /= "clear")
    /\ UNCHANGED <<app, svc, kept, told>>

\* The disk is under the floor, no app writes and the service does: the floor writes it down as stopped.
FloorService ==
    /\ disk = "short"
    /\ svc
    /\ kept' = TRUE
    /\ barred' = TRUE
    /\ UNCHANGED <<app, disk, svc, told>>

\* What is written down as stopped is stopped: by the floor, or by the service's own thread.
ServiceStops ==
    /\ kept
    /\ svc
    /\ svc' = FALSE
    /\ UNCHANGED <<app, disk, kept, barred, told>>

\* The service exits by itself.
ServiceEnds ==
    /\ svc
    /\ svc' = FALSE
    /\ UNCHANGED <<app, disk, kept, barred, told>>

\* The control plane answers what services to run.
Tell ==
    /\ ~told
    /\ told' = TRUE
    /\ UNCHANGED <<app, disk, svc, kept, barred>>

\* A look of the service's own thread at one that does not run.
ServiceLook ==
    /\ told
    /\ ~svc
    /\ IF Mode = "eager"
       THEN /\ svc' = TRUE
            /\ kept' = FALSE
       ELSE /\ kept' = (kept /\ disk /= "clear")
            /\ svc' = (~kept' /\ disk /= "short")
    /\ UNCHANGED <<app, disk, barred, told>>

Next ==
    \/ \E r \in Revs : Floor(r) \/ Freeze(r) \/ Wake(r) \/ Crash(r)
    \/ FloorWrites
    \/ Turn
    \/ TurnStarts
    \/ Restart
    \/ Deploy
    \/ DiskMoves
    \/ FloorService
    \/ ServiceStops
    \/ ServiceEnds
    \/ Tell
    \/ ServiceLook

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Turn)
    /\ WF_vars(TurnStarts)
    /\ WF_vars(FloorWrites)
    /\ WF_vars(ServiceStops)
    /\ WF_vars(Tell)
    /\ WF_vars(ServiceLook)

\* What the floor stopped never runs again while it is routed.
NeverRunsAgain == \A r \in Revs : held[r] /\ r = routed => running[r] = 0

\* A new deploy runs, unless it is frozen or the floor stops it too.
DeployRuns == routed = R2 ~> (running[R2] > 0 \/ frozen[R2] \/ held[R2])

\* No service is started under the floor, nor one the floor stopped before the disk was above twice the floor.
StartsWithRoom == [][~svc /\ svc' => disk /= "short" /\ ~barred]_vars

\* A service the floor wrote down as stopped does stop.
ServiceIsStopped == kept ~> ~svc

\* Once the disk stays above twice the floor, the service runs again, however often it ends.
ServiceRunsAgain == <>[](disk = "clear") => []<>svc
=============================================================================
