------------------------- MODULE ServiceOpsLastMC -------------------------
(* One service that a person may ask to be deleted at any point. That begins one last backup where the table lets one  *)
(* begin, and is refused elsewhere. A mark beside the service names that work, and counts only while it is in hand:    *)
(* the step that keeps the backup as complete removes the service, and any other end leaves it. A release of the       *)
(* control plane from before (`old`) runs beside this one and knows no mark: where it ends or begins work, the mark    *)
(* stays as it was. Apart from `ServiceOpsMC`, whose every claim would cost more with these.                           *)
(*                                                                                                                     *)
(* Each flag is a naive version the checks must catch:                                                                 *)
(*   AnyEnd   the last backup deletes the service however it ended                                                     *)
(*   Adopts   a delete takes a backup that is under way for the last one                                               *)
(*   Lingers  the mark does not say which work it is of, so it counts for whichever ends next                          *)
EXTENDS ServiceOpsClaims

CONSTANTS AnyEnd, Adopts, Lingers

VARIABLES
    mark,   \* the work whose end deletes the service, 0 for none: that may be over, as an older release leaves the mark
    last,   \* the last backup of the newest delete that was asked for, 0 before the first
    asked,  \* how many works had begun as that was asked for
    older,  \* whether a release from before ended that backup
    goneBy  \* the work whose end deleted the service, 0 while it is there

deleting == <<mark, last, asked, older, goneBy>>
all == <<vars, deleting>>

Gone == goneBy # 0

\* Whether the end of the work in hand is the end of the service.
Marked == work # 0 /\ mark # 0 /\ (Lingers \/ mark = work)

LastInit == Init /\ mark = 0 /\ last = 0 /\ asked = 0 /\ older = FALSE /\ goneBy = 0

\* A person asks for the delete. Asked again while that waits for its last backup, it is the same one, and no step.
AsksDelete ==
    /\ ~Gone
    /\ \/ Begin("backup", 0) /\ UNCHANGED clock
       \/ Adopts /\ work # 0 /\ kind[work] = "backup" /\ mark # work /\ UNCHANGED vars
    /\ mark' = work'
    /\ last' = work'
    /\ asked' = begun
    /\ older' = FALSE
    /\ UNCHANGED goneBy

\* What a step of the service's does to its delete. One that is gone has no work, and nobody says where it stands: its
\* server may go on. Work that is over takes the mark with it, unless a release from before ended it. New work of any
\* other kind leaves the mark that is there, the most an older release can do.
Follows(old) ==
    /\ Gone => UNCHANGED <<status, work, begun, records>>
    /\ older' = (older \/ (old /\ work # 0 /\ work = last /\ work' = 0))
    /\ UNCHANGED <<last, asked>>
    /\ IF work # 0 /\ work' = 0 /\ ~old
       THEN /\ goneBy' = IF Marked /\ (AnyEnd \/ records'[work] = "complete") THEN work ELSE goneBy
            /\ mark' = 0
       ELSE UNCHANGED <<mark, goneBy>>

LastNext == AsksDelete \/ (Next /\ \E old \in BOOLEAN : Follows(old))

LastSpec == LastInit /\ [][LastNext]_all /\ WF_all(Lapse /\ \E old \in BOOLEAN : Follows(old))

LastTypeOK == TypeOK /\ {mark, last, asked, goneBy} \subseteq 0..MaxWorks /\ older \in BOOLEAN

\* A service that is gone by a backup has all of it there, and what was written before the delete was asked for is in it.
GoneIsBackedUp == Gone => records[goneBy] = "complete" /\ goneBy > asked

\* No backup but its last deletes a service.
GoneByItsLast == Gone => goneBy = last

\* A service whose last backup is complete is gone, unless a release from before kept that.
GoesOnceComplete == last # 0 /\ records[last] = "complete" /\ ~older => goneBy = last

\* A mark is there without its work only where a release from before ended that.
MarkGoesWithItsWork == mark # 0 => mark = work \/ older

\* Whoever asked has a service that is gone, or one that is there and waits no more to be deleted.
Waits == ~Gone /\ Marked
DeleteEnds == Waits ~> ~Waits
=============================================================================
