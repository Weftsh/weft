------------------------------ MODULE Snapshots ------------------------------
(***************************************************************************)
(* A frozen app's snapshot on its server's disk.                           *)
(*                                                                         *)
(* Freezing checkpoints the app's process into an image folder and then    *)
(* writes a record saying the image is whole; waking restores the image    *)
(* or, with no record, starts the app afresh (the PRD's spin-down          *)
(* fallback). The agent takes these steps one at a time (freezing, waking  *)
(* and reconciling take turns), but it can crash between any two, and the  *)
(* app's container outlives it. The app's memory moves on while it serves; *)
(* a snapshot is of the memory it had when it was checkpointed.            *)
(*                                                                         *)
(* What could go wrong: a restore bringing back memory older than the app  *)
(* last had (it ran on after a restore, the agent crashed before           *)
(* forgetting the snapshot, and the snapshot was restored again), or a     *)
(* restore from an image a crash left half written.                        *)
(*                                                                         *)
(* FreezeWake.tla holds the router's side (when to freeze and wake, and    *)
(* that a frozen app stays down); here the asks may come at any time.      *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxMem,      \* how far the app's memory may move on (it serves this many times between stops)
    MaxCrashes,  \* how many times the agent may crash
    Early,       \* TRUE: the record is written before the checkpoint, not after it
    Late         \* TRUE: a wake forgets the snapshot after restoring it, not before

VARIABLES
    proc,     \* the app's process: "up" or "down"
    mem,      \* its memory, as how often it has served since it started afresh
    last,     \* the memory it had when it last went down
    image,    \* the image folder: "none", "partial" or "whole"
    held,     \* the memory a whole image holds
    record,   \* the record that the image is whole
    frozen,   \* frozen.json: the app is frozen, so the reconcile loop leaves it down
    pc,       \* the agent's step: "idle", or where it is in a freeze ("f...") or a wake ("w...")
    crashes,
    stale,    \* history: a restore brought back memory older than the app last had
    torn      \* history: a restore was made from a half-written image

vars == <<proc, mem, last, image, held, record, frozen, pc, crashes, stale, torn>>

Steps == {"idle", "fDiscard", "fRecordFirst", "fFrozen", "fCheckpoint", "fRecord",
          "wTake", "wRestore", "wClear", "wCold", "wUnfreeze"}

TypeOK ==
    /\ proc \in {"up", "down"}
    /\ mem \in 0..MaxMem
    /\ last \in 0..MaxMem
    /\ image \in {"none", "partial", "whole"}
    /\ held \in 0..MaxMem
    /\ record \in BOOLEAN
    /\ frozen \in BOOLEAN
    /\ pc \in Steps
    /\ crashes \in 0..MaxCrashes
    /\ stale \in BOOLEAN
    /\ torn \in BOOLEAN

Init ==
    /\ proc = "up"
    /\ mem = 0
    /\ last = 0
    /\ image = "none"
    /\ held = 0
    /\ record = FALSE
    /\ frozen = FALSE
    /\ pc = "idle"
    /\ crashes = 0
    /\ stale = FALSE
    /\ torn = FALSE

(***************************************************************************)
(* The app                                                                  *)
(***************************************************************************)

\* It serves a request: its memory moves on.
Serve ==
    /\ proc = "up"
    /\ mem < MaxMem
    /\ mem' = mem + 1
    /\ UNCHANGED <<held, proc, last, image, record, frozen, pc, crashes, stale, torn>>

\* It exits by itself.
Exit ==
    /\ proc = "up"
    /\ proc' = "down"
    /\ last' = mem
    /\ UNCHANGED <<held, mem, image, record, frozen, pc, crashes, stale, torn>>

(***************************************************************************)
(* Freezing, as the router asks: forget any old snapshot, write frozen.json, *)
(* checkpoint, then write the record.                                       *)
(***************************************************************************)

AskFreeze ==
    /\ pc = "idle"
    /\ proc = "up"
    /\ ~frozen
    /\ pc' = "fDiscard"
    /\ UNCHANGED <<held, proc, mem, last, image, record, frozen, crashes, stale, torn>>

\* The record first, then the image: a crash between leaves an image with no record, which nothing restores.
Discard ==
    /\ pc = "fDiscard"
    /\ record' = FALSE
    /\ image' = "none"
    /\ pc' = IF Early THEN "fRecordFirst" ELSE "fFrozen"
    /\ UNCHANGED <<held, proc, mem, last, frozen, crashes, stale, torn>>

\* The naive order: the record before the image is whole.
RecordFirst ==
    /\ pc = "fRecordFirst"
    /\ record' = TRUE
    /\ pc' = "fFrozen"
    /\ UNCHANGED <<held, proc, mem, last, image, frozen, crashes, stale, torn>>

WriteFrozen ==
    /\ pc = "fFrozen"
    /\ frozen' = TRUE
    /\ pc' = "fCheckpoint"
    /\ UNCHANGED <<held, proc, mem, last, image, record, crashes, stale, torn>>

\* CRIU stops the process with its memory in the image. If the process went down meanwhile, there is
\* nothing to checkpoint, and no snapshot.
Checkpoint ==
    /\ pc = "fCheckpoint"
    /\ IF proc = "up"
       THEN /\ image' = "whole"
            /\ held' = mem
            /\ last' = mem
            /\ proc' = "down"
            /\ pc' = IF Early THEN "idle" ELSE "fRecord"
       ELSE /\ pc' = "idle"
            /\ UNCHANGED <<image, held, last, proc>>
    /\ UNCHANGED <<mem, record, frozen, crashes, stale, torn>>

\* The checkpoint fails (CRIU refuses, the disk is full): its files are left half written, the process
\* runs on, and the agent stops it instead.
CheckpointFails ==
    /\ pc = "fCheckpoint"
    /\ proc = "up"
    /\ image' = "partial"
    /\ proc' = "down"
    /\ last' = mem
    /\ pc' = "idle"
    /\ UNCHANGED <<held, mem, record, frozen, crashes, stale, torn>>

WriteRecord ==
    /\ pc = "fRecord"
    /\ record' = TRUE
    /\ pc' = "idle"
    /\ UNCHANGED <<held, proc, mem, last, image, frozen, crashes, stale, torn>>

(***************************************************************************)
(* Waking, as the router asks: restore the snapshot if there is a record of *)
(* one, start afresh if not or if the restore fails, then clear frozen.json.*)
(***************************************************************************)

AskWake ==
    /\ pc = "idle"
    /\ frozen
    /\ pc' = IF record THEN (IF Late THEN "wRestore" ELSE "wTake") ELSE "wCold"
    /\ UNCHANGED <<held, proc, mem, last, image, record, frozen, crashes, stale, torn>>

\* The record goes before the restore: from here on, nothing restores this snapshot again.
Take ==
    /\ pc = "wTake"
    /\ record' = FALSE
    /\ pc' = "wRestore"
    /\ UNCHANGED <<held, proc, mem, last, image, frozen, crashes, stale, torn>>

\* A process still up (a crash left it running) is left as it is.
Restore ==
    /\ pc = "wRestore"
    /\ IF proc = "down" /\ image /= "none"
       THEN /\ proc' = "up"
            /\ mem' = IF image = "whole" THEN held ELSE 0
            /\ stale' = (stale \/ (image = "whole" /\ held < last))
            /\ torn' = (torn \/ image = "partial")
       ELSE UNCHANGED <<proc, mem, stale, torn>>
    /\ pc' = "wClear"
    /\ UNCHANGED <<held, last, image, record, frozen, crashes>>

\* CRIU cannot restore it (its port was taken meanwhile): it starts afresh.
RestoreFails ==
    /\ pc = "wRestore"
    /\ pc' = "wCold"
    /\ UNCHANGED <<held, proc, mem, last, image, record, frozen, crashes, stale, torn>>

Clear ==
    /\ pc = "wClear"
    /\ image' = "none"
    /\ record' = FALSE
    /\ pc' = "wUnfreeze"
    /\ UNCHANGED <<held, proc, mem, last, frozen, crashes, stale, torn>>

Cold ==
    /\ pc = "wCold"
    /\ image' = "none"
    /\ record' = FALSE
    /\ IF proc = "down" THEN /\ proc' = "up" /\ mem' = 0 ELSE UNCHANGED <<proc, mem>>
    /\ pc' = "wUnfreeze"
    /\ UNCHANGED <<held, last, frozen, crashes, stale, torn>>

Unfreeze ==
    /\ pc = "wUnfreeze"
    /\ frozen' = FALSE
    /\ pc' = "idle"
    /\ UNCHANGED <<held, proc, mem, last, image, record, crashes, stale, torn>>

(***************************************************************************)
(* The reconcile loop, between the agent's other steps, and the agent       *)
(* crashing and starting again (containers outlive it).                     *)
(***************************************************************************)

\* A frozen app's process is stopped; one not frozen is started afresh if it is down.
Reconcile ==
    /\ pc = "idle"
    /\ \/ /\ frozen /\ proc = "up"
          /\ proc' = "down" /\ last' = mem
          /\ UNCHANGED mem
       \/ /\ ~frozen /\ proc = "down"
          /\ proc' = "up" /\ mem' = 0
          /\ UNCHANGED last
    /\ UNCHANGED <<held, image, record, frozen, pc, crashes, stale, torn>>

\* Snapshots nothing will restore go: an image with no record, and one of an app no longer frozen.
CleanUp ==
    /\ pc = "idle"
    /\ \/ /\ ~record /\ image /= "none"
          /\ image' = "none" /\ UNCHANGED record
       \/ /\ ~frozen /\ record
          /\ record' = FALSE /\ image' = "none"
    /\ UNCHANGED <<held, proc, mem, last, frozen, pc, crashes, stale, torn>>

\* A crash in the middle of a checkpoint leaves its files half written, with the process down or not.
Crash ==
    /\ pc /= "idle"
    /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ pc' = "idle"
    /\ IF pc = "fCheckpoint" /\ proc = "up"
       THEN /\ image' = "partial"
            /\ \/ UNCHANGED <<proc, last>>
               \/ /\ proc' = "down" /\ last' = mem
       ELSE UNCHANGED <<image, proc, last>>
    /\ UNCHANGED <<held, mem, record, frozen, stale, torn>>

AgentStep ==
    \/ AskFreeze \/ Discard \/ RecordFirst \/ WriteFrozen \/ Checkpoint \/ CheckpointFails \/ WriteRecord
    \/ AskWake \/ Take \/ Restore \/ RestoreFails \/ Clear \/ Cold \/ Unfreeze

Next == Serve \/ Exit \/ AgentStep \/ Reconcile \/ CleanUp \/ Crash

\* The agent, once it has begun a freeze or a wake, carries on with it.
Fairness ==
    /\ WF_vars(Discard \/ RecordFirst \/ WriteFrozen \/ Checkpoint \/ WriteRecord)
    /\ WF_vars(Take \/ Restore \/ Clear \/ Cold \/ Unfreeze)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold                                                           *)
(***************************************************************************)

\* A restore brings back the memory the app had when it last went down, never older.
RestoresOnlyTheLatest == ~stale

\* A restore is made only from an image the checkpoint finished.
RestoresOnlyWholeImages == ~torn

\* A wake that has begun ends, with the app running and frozen.json cleared.
WakesEnd == pc \in {"wTake", "wRestore", "wClear", "wCold", "wUnfreeze"} ~> pc = "idle"
=============================================================================
